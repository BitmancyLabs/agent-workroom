//! The line of turns that wait for room.
//!
//! The person may set two limits, both off until they do (docs/agents.md): how many turns run at once on an account
//! or model server (`agent.turns_at_once`), and, for the machine, how many run at once (`machine.turns`) and how much
//! memory stays free (`machine.free_memory`). A turn that one of them has no room for waits in line, and starts by
//! itself once there is room:
//!
//! - **One line**, kept in the database (`turn_line`). At its front stands what was put there: a turn that was under way
//!   and goes on (after a restart, or started again by Workroom), and what the person let go first. Of the rest, work
//!   that is under way ([`UNDER_WAY`]) goes before work that has not begun, whose turns count as having come
//!   [`NEW_WAITS`] later than they did ([`in_order`]); each of the two keeps the order it came in. A turn passes one
//!   that waits for another limit; those that wait for the same limit go in the line's order. A turn that comes asks at
//!   the place it would have in the line, so it never takes what one before it there waits for.
//! - **Every start asks here** (`Engine::place`), from `begin_turn_with`, under the start lock and before the task's
//!   files are copied. The place is taken there and kept until the turn is written or its start fails, so two starts
//!   never get the same one. A start that has to wait is no error: it gives [`IN_LINE`] for the turn's id.
//! - **A side question never stands in line** (`aside.rs`): with no room it is refused, and says so.
//! - **Quick chats and a project's coordinator never wait for room**; an answer to an agent's question goes into the turn that
//!   asked and starts none. They count on their account and not on the machine, as a turn that only reads does.
//! - **The next one starts** when a turn ends, when the person changes the line, and with the schedules' look every
//!   few seconds, which sees a changed limit and memory that came free (`Engine::line_soon`).
//! - **One alone always starts**, as with the heavy commands (`check_line.rs`): while no turn that counts on this machine
//!   runs, the first in line starts however little memory is free, so none waits for ever for memory that other
//!   programs hold. That is the memory limit's rule alone: a limit by number holds whatever runs, and the pause between
//!   two starts ([`check_line::SETTLE`]) stays. When the first has waited for memory for longer than [`STILL`] all the same, its task
//!   says once what holds it (`Engine::say_still`).
//! - A paused project, an account that rests after its usage limit, or a model server that is off (`server_off.rs`)
//!   keeps its tasks' places without holding up those behind them. The start of a workflow's step whose account rests comes
//!   here for that alone (`turn/begin.rs`), and goes a moment after the first reset of an account that may take it. For its server a quick chat waits here too, and for
//!   nothing else. Whatever else refuses a start (a budget, say) is asked when the turn's time comes; the task
//!   then leaves the line and says why.
//! - **A turn of an agent the person paused** (`agent_pause.rs`) waits here too, whatever it is, a quick chat's and a
//!   coordinator's as well, and holds up nobody behind it. More than one can wait then for one task (`turn_behind.rs`).
//! - **A turn the person did not ask for** waits here too while they keep the rest of its account's plan for themselves
//!   (`kept_for_me.rs`), and holds up nobody behind it: a coordinator's own turn as well, and with no limit set. Who asked
//!   is decided where the turn starts and kept in its row, so a restart makes nobody's turn the person's. They can let
//!   one go, and what they write to its task does.
//! - While Workroom waits to restart (`restart.rs`) the line starts nothing, and every task keeps its place. What was to
//!   start meanwhile and is kept for after the restart never began: it takes no room, and asks here behind the line.

use std::time::Instant;

use super::read_once::{self, reading_once};
use super::*;

/// What a turn's start gives for the turn's id when the task waits in line instead.
pub(super) const IN_LINE: i64 = -1;
/// How long the first in line waits for memory before its task says what holds it, in seconds.
const STILL: u64 = 10 * 60;
pub(super) const GB: u64 = 1 << 30;
/// Whether a turn that no step made was cut and is to start again. Not one that a restart held back before it began
/// (`turn_behind::cut_began`).
const OWN_CUT: &str = "SELECT 1 FROM resume_after_limit WHERE task_id = ?1 AND by NOT LIKE 'workflow:%' AND (held = 0 OR chain != 0)";
/// How much later than it did a turn of a task that has not begun counts as having come, in seconds.
const NEW_WAITS: i64 = 2 * 60 * 60;
/// Whether the task of a row `l` is under way, by its own sessions and turns: it was in a step twice, has work that could
/// not be kept yet, kept a commit, or a turn of it that could write ended well.
const UNDER_WAY: &str =
    "(EXISTS (SELECT 1 FROM tasks k WHERE k.id = l.task_id AND EXISTS (SELECT 1 \
       FROM json_each(CASE WHEN json_valid(k.visits) THEN k.visits ELSE '{}' END) v \
       WHERE v.type = 'integer' AND v.value > 1)) \
     OR EXISTS (SELECT 1 FROM sessions s WHERE s.task_id = l.task_id AND (s.work_pending <> '' \
       OR EXISTS (SELECT 1 FROM turns t WHERE t.session_id = s.id \
         AND (t.commit_sha <> '' OR t.state = 'done' AND t.read_only = 0)))))";

/// What a turn's place in the line goes by.
#[derive(Clone, Copy)]
struct Stands {
    /// It was put at the front (`turn_behind::FRONT`).
    front: bool,
    under_way: bool,
    since: i64,
}

/// The order of the line, as places in `line`, which is by `pos`: what stands at the front, then the two groups, each in
/// its own order. Merged and not sorted: `since` need not grow with `pos`.
fn in_order(line: &[Stands]) -> Vec<usize> {
    let (mut order, rest): (Vec<usize>, Vec<usize>) = (0..line.len()).partition(|&i| line[i].front);
    let (under_way, new): (Vec<usize>, Vec<usize>) =
        rest.into_iter().partition(|&i| line[i].under_way);
    let (mut under_way, mut new) = (under_way.into_iter().peekable(), new.into_iter().peekable());
    while let (Some(&u), Some(&n)) = (under_way.peek(), new.peek()) {
        let new_first = line[n].since + NEW_WAITS <= line[u].since;
        order.extend(if new_first {
            new.next()
        } else {
            under_way.next()
        });
    }
    order.extend(under_way.chain(new));
    order
}

/// A turn that takes room: on an account, and on the machine too unless it builds nothing (it only reads, or talks).
#[derive(Clone, Debug, PartialEq)]
struct Use {
    account: String,
    builds: bool,
}

/// A turn that asks for room, as the walk along the line sees it.
#[derive(Clone, Debug)]
struct Want {
    takes: Use,
    /// The person said to start it without waiting for room.
    now: bool,
    /// Something else than room keeps it from starting.
    held: bool,
}

/// The limits, and what of the machine they are held against.
#[derive(Clone, Debug, Default)]
struct Limits {
    accounts: HashMap<String, u64>,
    turns: u64,
    /// How many GB must stay free, and how many bytes are free now, where that can be read.
    memory: u64,
    free: Option<u64>,
    /// A turn started so lately that what it needs is not in `free` yet.
    settling: bool,
}

impl Limits {
    fn none(&self) -> bool {
        self.accounts.is_empty() && self.turns == 0 && self.memory == 0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Short {
    Account,
    Turns,
    Memory,
    /// A turn has just started, and what it needs does not show in the free memory yet.
    Settling,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    Goes,
    Held,
    /// It waits for this, with so many before it that wait for the same.
    Waits(Short, usize),
}

/// Who of the line has room now, in its order, beside the turns that run.
fn walk(limits: &Limits, running: &[Use], line: &[Want]) -> Vec<Verdict> {
    let mut on: HashMap<&str, u64> = HashMap::new();
    let mut machine = 0;
    for u in running {
        *on.entry(&u.account).or_default() += 1;
        machine += u64::from(u.builds);
    }
    let mut settling = limits.settling;
    let mut waits: Vec<(Short, &str)> = Vec::new();
    line.iter()
        .map(|w| {
            if w.held {
                return Verdict::Held;
            }
            let account = w.takes.account.as_str();
            let full = |n: Option<&u64>, used: u64| n.is_some_and(|n| *n > 0 && used >= *n);
            let short = if w.now {
                None
            } else if full(
                limits.accounts.get(account),
                on.get(account).copied().unwrap_or(0),
            ) {
                Some(Short::Account)
            } else if !w.takes.builds {
                None
            } else if full(Some(&limits.turns), machine) {
                Some(Short::Turns)
            } else if limits.memory > 0
                // One alone goes whatever is free.
                && machine > 0
                && limits.free.is_some_and(|f| f < limits.memory * GB)
            {
                Some(Short::Memory)
            } else if limits.memory > 0 && settling {
                Some(Short::Settling)
            } else {
                None
            };
            if let Some(short) = short {
                let same = |(s, a): &&(Short, &str)| match short {
                    Short::Account => *s == Short::Account && *a == account,
                    Short::Turns | Short::Memory | Short::Settling => *s != Short::Account,
                };
                let ahead = waits.iter().filter(same).count();
                waits.push((short, account));
                return Verdict::Waits(short, ahead);
            }
            *on.entry(account).or_default() += 1;
            machine += u64::from(w.takes.builds);
            settling |= w.takes.builds;
            Verdict::Goes
        })
        .collect()
}

/// How long `first`, the first in line that waits for memory, has been that, looked at now. `still` keeps since when;
/// another one, or none, begins the count again.
fn stood(still: &mut Option<(i64, Instant)>, first: Option<i64>, now: Instant) -> Duration {
    *still = first.map(|task| match *still {
        Some((t, since)) if t == task => (t, since),
        _ => (task, now),
    });
    still.map_or(Duration::ZERO, |(_, since)| {
        now.saturating_duration_since(since)
    })
}

/// What a task is told that has waited for memory for longer than [`STILL`]. Only what the computer reports: memory its
/// graphics driver keeps until somebody asks for it counts as used too.
fn still_words(need: u64, free: u64) -> String {
    format!(
        "It has waited for memory for more than {} minutes. {need} GB must be free for it to start while another agent \
         runs, and this computer reports {:.1} GB as free. The rest counts as used by other programs on this computer, \
         the agents that run among them. It starts by itself once {need} GB is free or no other agent runs. To let it \
         start sooner, set a lower number in Settings, under Memory that must stay free.",
        STILL / 60,
        free as f64 / GB as f64
    )
}

/// The turns that run now, each with what it takes: found by an index of their own (`turns_running`), as every turn there
/// ever was is in that table, long prompts and all.
pub(super) const RUNS_NOW: &str =
    "SELECT s.task_id, COALESCE(m.account, '') AS account, t.read_only, t.tries FROM turns t \
     JOIN sessions s ON s.id = t.session_id LEFT JOIN meter m ON m.turn_id = t.id WHERE t.state = 'running'";

/// What of the line is kept in memory only.
#[derive(Clone, Default)]
pub(super) struct Room {
    /// The places taken by starts under way, by task, until their turn is written or they fail.
    taking: HashMap<i64, Use>,
    /// The tasks of the line whose start is under way.
    starting: HashSet<i64>,
    /// When a turn that builds last got its place.
    built: Option<Instant>,
    /// The first in line that waits for memory, and since when it is that.
    still: Option<(i64, Instant)>,
}

/// A place taken for a turn that starts. Dropping it gives it back: a turn that was written is counted from the
/// database by then.
pub(super) struct Taken {
    engine: Arc<Engine>,
    task_id: i64,
}

impl Drop for Taken {
    fn drop(&mut self) {
        lock(&self.engine.room).taking.remove(&self.task_id);
    }
}

/// A turn that has to wait: what it is started with.
pub(super) struct Waiting<'a> {
    pub sid: i64,
    pub task_id: i64,
    pub prompt: &'a str,
    pub by: &'a str,
    /// What its caller gave the agent to be told first.
    pub preface: &'a str,
    pub extra: &'a composer::Extra,
    pub account: &'a str,
    pub access: Access,
}

/// One row of the line.
struct Entry {
    task_id: i64,
    account: String,
    access: Access,
    /// The person said to start it without waiting for room.
    now: bool,
    /// They let it use the part of its account's plan they keep for themselves, with that or by writing to its task.
    let_go: bool,
    /// It stands behind the task's first, and starts in its place ([`Engine::start_instead`]).
    behind: bool,
    /// The look along the line found where it goes on: `account` is that one, and its row's is its own still.
    goes_on: bool,
    stands: Stands,
    /// As the table has it: what a look read is held against it later (`Engine::stands_so`).
    row: Value,
}

impl Entry {
    /// Of a row of the line, with `under_way` beside its columns.
    fn of(mut row: Value) -> Entry {
        let under_way = row.as_object_mut().and_then(|r| r.remove("under_way"));
        Entry {
            stands: Stands {
                front: row["pos"].as_i64().unwrap_or(1) <= 0,
                under_way: under_way == Some(json!(1)),
                since: row["since"].as_i64().unwrap_or(0),
            },
            task_id: row["task_id"].as_i64().unwrap_or(0),
            account: row["account"].as_str().unwrap_or("").to_string(),
            access: Access::of_row(&row),
            now: row["now"] == json!(1),
            let_go: row["now"] != json!(0),
            behind: false,
            goes_on: false,
            row,
        }
    }

    fn text(&self, key: &str) -> &str {
        self.row[key].as_str().unwrap_or("")
    }
}

/// What else than room keeps a turn of the line from starting.
struct Held {
    /// The word of it: `server` for a model server that is off, `kept` for a plan whose rest the person keeps for
    /// themselves, `paused` for an agent the person paused, `limit` for an account that rests, `held` for anything else.
    what: &'static str,
    why: String,
    /// When it goes, for `limit`.
    at: Option<i64>,
}

impl Held {
    fn by(what: &'static str, why: String) -> Held {
        let at = None;
        Held { what, why, at }
    }
}

impl From<String> for Held {
    fn from(why: String) -> Held {
        Held::by("held", why)
    }
}

impl From<&str> for Held {
    fn from(why: &str) -> Held {
        why.to_string().into()
    }
}

/// The line as it stands: each entry, why something else than room holds it, and what the walk says of it.
struct Look {
    line: Vec<(Entry, Option<Held>, Verdict)>,
    limits: Limits,
}

fn turns_words(n: u64) -> String {
    format!("{n} turn{}", if n == 1 { "" } else { "s" })
}

/// The end of what the conversation says of a turn that waits: when it goes on, and what the person can do sooner.
fn goes_on_when(held_by: Option<&str>, step_has_one: bool) -> &'static str {
    match held_by {
        // Its reason says when.
        Some("kept") => ".",
        Some("limit") if step_has_one => ". It starts by itself then. To go on sooner, set another account for this step's agent on the Agents page and run this step again, or move the item to another step.",
        Some("limit") => ". It starts by itself then. To go on sooner, give the item another account, or move it to another step.",
        Some("paused") => ". It goes on once you start that agent again.",
        Some("server") => ". It starts by itself once the server answers.",
        _ => ". It starts by itself when there is room.",
    }
}

impl Engine {
    /// What stands for an account in the limits: its model server, when it runs on one of the person's own, so that
    /// two accounts on one server share its room; else the account.
    fn room_of_account(agents: &crate::settings::Agents, id: &str) -> String {
        budgets::agent_of_account(agents, id)
            .and_then(|a| a.server.as_ref())
            .filter(|s| s.key.is_none())
            .map_or_else(|| id.to_string(), |s| s.base_url())
    }

    fn room_limits(&self, room: &Room) -> Limits {
        let agents = self.agents();
        let mut accounts: HashMap<String, u64> = HashMap::new();
        for (id, n) in &agents.turns_at_once {
            let most = accounts
                .entry(Self::room_of_account(&agents, id))
                .or_insert(*n);
            *most = (*most).min(*n);
        }
        let memory = agents.machine_free_memory;
        Limits {
            accounts,
            turns: agents.machine_turns,
            memory,
            free: (memory > 0).then(crate::memory::free).flatten(),
            settling: room
                .built
                .is_some_and(|b| b.elapsed() < check_line::settle()),
        }
    }

    /// Quick chats, a team chat's among them, a project's coordinator, and a side question: talking never waits for room.
    /// A pause of their agent holds the first two all the same ([`Engine::line_held`]), and refuses the last.
    fn never_waits(&self, task_id: i64) -> bool {
        self.is_chat(task_id) || self.is_lead(task_id) || self.is_side(task_id)
    }

    /// Why a side question (`aside.rs`) has no room now, by the limits the person set: it does not stand in line, and is
    /// not started then. None when there is room.
    pub(super) fn no_room_beside(&self, account: &str) -> R<Option<String>> {
        let room = lock(&self.room);
        let limits = self.room_limits(&room);
        if limits.none() {
            return Ok(None);
        }
        let using = self.using(&room)?;
        let its = Self::room_of_account(&self.agents(), account);
        let on = using.values().filter(|u| u.account == its).count() as u64;
        if let Some(n) = limits.accounts.get(&its).filter(|n| **n > 0 && on >= **n) {
            return Ok(Some(format!(
                "{} is busy: you let {} run on it at once",
                self.account_name(account),
                turns_words(*n)
            )));
        }
        let builds = using.values().any(|u| u.builds);
        Ok(limits
            .free
            .filter(|free| builds && *free < limits.memory * GB)
            .map(|free| {
                format!(
                    "this computer is short of memory: {:.1} GB is free, and you want {} GB to stay free",
                    free as f64 / GB as f64,
                    limits.memory
                )
            }))
    }

    /// The turns that take room now, by task: those that run, those a restart cut and that go on by themselves (they
    /// keep their place, but hold up nobody while they can't: [`Engine::cut_keeps_place`]), and the starts under way.
    fn using(&self, room: &Room) -> R<HashMap<i64, Use>> {
        let back: Vec<i64> = lock(&self.bringing).keys().copied().collect();
        let mut cut = self.db(|c| {
            db::rows(
                c,
                "SELECT r.task_id, r.extra, '' AS account, \
                 (SELECT t.read_only FROM turns t WHERE t.session_id = r.session_id ORDER BY t.id DESC LIMIT 1) AS read_only, \
                 (SELECT t.tries FROM turns t WHERE t.session_id = r.session_id ORDER BY t.id DESC LIMIT 1) AS tries \
                 FROM resume_after_limit r WHERE r.why = 'restart' AND r.held = 0 AND r.tries = 0 \
                 AND NOT EXISTS (SELECT 1 FROM turn_line l WHERE l.task_id = r.task_id)",
                [],
            )
        })?;
        cut.retain(|r| self.cut_keeps_place(r));
        // Read after the cut ones, so that one that starts between the two reads is in this one.
        let rows = self.db(|c| {
            let mut rows = db::rows(c, RUNS_NOW, [])?;
            rows.extend(cut);
            for id in &back {
                rows.extend(db::rows(
                    c,
                    "SELECT s.task_id, '' AS account, t.read_only, t.tries FROM turns t JOIN sessions s ON s.id = t.session_id \
                     WHERE s.task_id = ?1 ORDER BY t.id DESC LIMIT 1",
                    params![id],
                )?);
            }
            Ok(rows)
        })?;
        let agents = self.agents();
        let mut using = HashMap::new();
        for r in rows {
            let task_id = r["task_id"].as_i64().unwrap_or(0);
            let account = match r["account"].as_str() {
                Some(a) if !a.is_empty() => a.to_string(),
                _ => self.agent_id(task_id),
            };
            using.insert(
                task_id,
                Use {
                    account: Self::room_of_account(&agents, &account),
                    builds: !Access::of_row(&r).read_only() && !self.never_waits(task_id),
                },
            );
        }
        using.extend(room.taking.iter().map(|(t, u)| (*t, u.clone())));
        Ok(using)
    }

    /// Whether a turn that a restart cut goes on at once, and so keeps its place. One whose start was refused once
    /// (`tries`) does not, nor one that goes after what stands in the line for its task, which may wait for that very
    /// place: both are left out by [`Engine::using`]. Nor does one whose account rests, until the reset, or whose
    /// folder git can't read (`copy_unread.rs`), until that is back. Each asks for room like any other then, from the front.
    fn cut_keeps_place(&self, row: &Value) -> bool {
        let task_id = row["task_id"].as_i64().unwrap_or(0);
        self.unread_told(task_id).0.is_empty()
            && self
                .would_rest(task_id, &composer::Extra::stored_in(row))
                .is_none()
    }

    fn line_entries(&self) -> R<Vec<Entry>> {
        let sql = format!(
            "SELECT l.*, {UNDER_WAY} AS under_way FROM turn_line l ORDER BY l.pos, l.task_id"
        );
        let rows = self.db(|c| db::rows(c, &sql, []))?;
        let mut line: Vec<_> = rows.into_iter().map(|r| Some(Entry::of(r))).collect();
        let stands: Vec<Stands> = line.iter().flatten().map(|e| e.stands).collect();
        let order = in_order(&stands).into_iter();
        Ok(order.filter_map(|i| line[i].take()).collect())
    }

    /// The rows of the line in its order, each with its task.
    pub(super) fn line_rows(&self) -> Vec<(i64, Value)> {
        let line = self.line_entries().unwrap_or_default();
        line.into_iter().map(|e| (e.task_id, e.row)).collect()
    }

    fn line_entry(&self, task_id: i64) -> Option<Entry> {
        self.db(|c| {
            let sql = format!(
                "SELECT l.*, {UNDER_WAY} AS under_way FROM turn_line l WHERE l.task_id = ?1"
            );
            db::one(c, &sql, params![task_id])
        })
        .ok()
        .flatten()
        .map(Entry::of)
    }

    /// The step's start that waits behind the request `ask` to combine two versions, and can start now in its place: its
    /// agent may write, so it is told of them as it begins (`combining.rs`) and one turn does both. Any start can once
    /// they are combined.
    fn start_instead(&self, ask: &Entry) -> Option<Entry> {
        if !turn_behind::asks_to_combine(&ask.row) {
            return None;
        }
        let behind = self.turns_behind(ask.task_id);
        let mut row = behind.into_iter().find(turn_behind::is_steps_start)?;
        row["task_id"] = json!(ask.task_id);
        for its in ["pos", "since"] {
            row[its] = ask.row[its].clone();
        }
        // Its agent as the file is now, as where it comes up (`come_up_in`): what held it may have been its pause.
        row["anew"] = json!(1);
        if ask.let_go {
            row["now"] = ask.row["now"].clone();
        }
        let start = Entry {
            behind: true,
            stands: ask.stands,
            ..Entry::of(row)
        };
        let command = rest::is_agent_command(start.text("prompt"));
        let told = !start.access.keeps_nothing() && !command;
        let goes = told || !self.combining(ask.task_id);
        (goes && self.line_held(&start).is_none()).then_some(start)
    }

    /// Why something else than room keeps a task of the line from starting now.
    fn line_held(&self, e: &Entry) -> Option<Held> {
        if let Some(why) = self.task_held(e.task_id) {
            return Some(why.into());
        }
        // A cut turn whose folder git can't read takes no room while it waits, and goes on once git can read it.
        if line_again::tries_again(&e.row, e.behind) {
            let unread = self.unread_told(e.task_id).0;
            if !unread.is_empty()
                && self
                    .row("tasks", e.task_id)
                    .is_ok_and(|t| self.copies_unread(&t).is_some())
            {
                return Some(unread.into());
            }
        }
        // Never: it leaves the line, or the turn of the step the item is in now takes its place (`turn_behind.rs`).
        let left = self
            .row("tasks", e.task_id)
            .is_ok_and(|t| turn_behind::is_left(&e.row, &Self::step_of_turn(&t), &Value::Null));
        // Before what passes by itself: only the person starts the agent again.
        let pause = (!left).then(|| self.entry_paused(e)).flatten();
        self.pause_found(e.task_id, pause.clone());
        if left {
            return Some("the item has left the step that this turn was of".into());
        }
        if let Some(pause) = pause {
            return Some(Held::by("paused", pause.why()));
        }
        if let Some((account, at)) = self.entry_rests(e) {
            let (name, when) = (self.account_name(&account), rest::when(at));
            let why = format!("the account {name} rests until {when} after its usage limit");
            // What the person started or wrote stays in the line for them, where they can take it out. Not a turn that was
            // cut and waited for the reset before it came here, nor one of the step's that a pause stopped.
            let cut = e.text("again") == "limit"
                || e.row["stopped"] != json!(0) && !turn_behind::is_own_cut(&e.row);
            if !cut && !Self::is_workflows_start(e) {
                return Some(why.into());
            }
            return Some(Held {
                what: "limit",
                why,
                at: Some(at),
            });
        }
        if self.starts_no_turns() {
            return Some("Workroom waits to restart, and starts no turn until it has".into());
        }
        if let Some(why) = self.server_holds(e.task_id, &composer::Extra::stored_in(&e.row)) {
            return Some(Held::by("server", why));
        }
        if !matches!(self.running_session(e.task_id), Ok(None)) || self.bringing_back(e.task_id) {
            return Some("its last turn has not ended yet".into());
        }
        // The turn goes to the result, or is not needed any more (`made.rs`).
        if self.is_making(e.task_id) {
            return Some("Workroom is writing the files a command writes again".into());
        }
        // What a workflow does with a message comes first; a turn the workflow itself started is part of that. The person's
        // own that was cut goes behind the start of a step that the workflow is about to make.
        let own = e.text("how") != "turn" || turn_behind::is_own_cut(&e.row);
        // What the workflow wrote before it let the task go is in the row that is read after that is asked.
        read_once::task_anew(e.task_id);
        if own && self.not_while_flowing(e.task_id).is_err() {
            return Some("its workflow is acting on it".into());
        }
        // Another agent's message starts nothing while the item waits for the person, or for room in its workflow.
        let woken = self
            .row("tasks", e.task_id)
            .ok()
            .filter(|_| e.text("how") == "wake");
        if let Some(task) = woken {
            if !actions::Flow::of(&task).waiting_for_person().is_empty() {
                return Some("its workflow waits for you first".into());
            }
            if task_facts::waits_for_room(&task) {
                return Some("its workflow waits for room first".into());
            }
        }
        if let Some((why, at)) = line_again::held(&e.row, crate::clock::clock()) {
            return Some(Held {
                what: "refused",
                why,
                at: Some(at),
            });
        }
        // Last, as the one of these that the person can let go. Not where it goes on with another account.
        let kept = self.plan_holds(e);
        self.kept_found(e.task_id, kept.clone().map(|(_, k)| (k, e.goes_on)));
        let (account, kept) = kept.filter(|_| !e.goes_on)?;
        Some(Held::by("kept", kept.why(&self.account_name(&account))))
    }

    /// While held turns go on: the next account, or the one a turn that nothing holds runs on now. None where it is held.
    fn goes_on_at(&self, e: &Entry) -> Option<String> {
        if !self.agents().kept_goes_on || e.let_go || kept_for_me::row_of_person(&e.row) {
            return None;
        }
        let extra = composer::Extra::stored_in(&e.row);
        let anew = turn_behind::anew_in(&e.row);
        if let Some(moved) = self.goes_on_next(e.task_id, &extra, anew) {
            return Some(moved.to);
        }
        let (on, model) = self.runs_next(e.task_id, &extra, anew)?;
        self.kept_back(&on, &model).is_none().then_some(on)
    }

    /// The account whose reset this turn of the line waits for, and when it goes then. None where one that may take it is
    /// free. A step's start goes on whichever is free first. A turn that waited for the reset already goes on on its own
    /// account, whatever is free.
    fn entry_rests(&self, e: &Entry) -> Option<(String, i64)> {
        let own = self.account_for(e.task_id, &composer::Extra::stored_in(&e.row))?;
        if e.text("again") == "limit" && e.row["stopped"] != json!(0) {
            return self.goes_after_rest(&own).map(|at| (own, at));
        }
        self.first_reset(e.task_id, own, Self::is_workflows_start(e))
    }

    /// Whether it is the start of a step that its workflow asked for.
    fn is_workflows_start(e: &Entry) -> bool {
        turn_behind::is_steps_start(&e.row) && e.text("by").starts_with("workflow:")
    }

    /// The pause of the agent that takes this turn of the line.
    fn entry_paused(&self, e: &Entry) -> Option<agent_pause::Pause> {
        let task = self.row("tasks", e.task_id).ok()?;
        let extra = composer::Extra::stored_in(&e.row);
        // A person's message, and another agent's, put the step's agent on the item, as their starts do.
        let anew = e.text("how") != "turn" || turn_behind::anew_in(&e.row);
        self.paused_next(&task, &extra, anew)
    }

    /// The account and its limit that holds this turn of the line now, also where it may go on elsewhere (`goes_on_at`).
    fn plan_holds(&self, e: &Entry) -> Option<(String, kept_for_me::KeptBack)> {
        // As its start will read them.
        let anew = turn_behind::anew_in(&e.row);
        (!e.let_go && !kept_for_me::row_of_person(&e.row))
            .then(|| self.runs_next(e.task_id, &composer::Extra::stored_in(&e.row), anew))
            .flatten()
            .and_then(|(a, model)| self.kept_back(&a, &model).map(|kept| (a, kept)))
    }

    /// Whether the person asked for a turn that is to start, or let it go: the part of a plan they keep for themselves
    /// is for it too. So is it for one that goes on where it was cut.
    pub(super) fn asked_for(&self, task_id: i64, by: &str, extra: &composer::Extra) -> bool {
        if extra.from_line {
            // One that takes the place of the first was looked at for that itself.
            return extra.over_ask
                || self
                    .line_entry(task_id)
                    .is_none_or(|e| e.let_go || kept_for_me::row_of_person(&e.row));
        }
        let goes_on = extra.front || extra.goes_on;
        goes_on
            || extra.message
            || extra.queued.is_some()
            || extra.for_person
            || kept_for_me::asked_by_person(by, &acting::acting_for().unwrap_or_default())
    }

    /// The person asked something of a task whose turn waits for the part of a plan they keep for themselves: that turn
    /// comes first, so it starts now, and uses that part. Room it still waits for.
    pub(super) fn let_go_for_person(&self, task_id: i64) {
        let Some(e) = self.line_entry(task_id) else {
            return;
        };
        let paused = self.entry_paused(&e).is_some();
        if !paused && self.line_again_clear(task_id) {
            self.line_changed();
            self.line_soon();
        }
        let Some((account, _)) = self.plan_holds(&e) else {
            return;
        };
        let let_go = self.db(|c| {
            db::exec(
                c,
                "UPDATE turn_line SET now = 2 WHERE task_id = ?1 AND now = 0",
                params![task_id],
            )
        });
        // While its agent is paused it does not go now, and nothing is said of the plan.
        if let_go.is_ok_and(|n| n > 0) && !paused {
            let words = format!(
                "You asked for something here, so the turn that waited goes first and does not wait any more: it uses the part of {} \
                 you keep for yourself.",
                self.account_name(&account)
            );
            self.tell(task_id, e.row["session_id"].as_i64().unwrap_or(0), &words);
            self.line_changed();
            self.line_soon();
        }
    }

    /// While the rest of a plan is kept and turns wait for it: whether its limit has reset, or less of it is used.
    pub(super) fn plans_look(self: &Arc<Self>) {
        let line = self.line_entries().unwrap_or_default();
        let holding = line
            .iter()
            .filter(|e| self.entry_paused(e).is_none())
            .filter_map(|e| self.plan_holds(e));
        self.plans_tick(holding.map(|(account, _)| account).collect());
    }

    /// The line, walked. A `coming` turn is walked with it, where it would stand as the last to come, or in front of it,
    /// and its verdict is given apart; the entries of tasks whose start has its place already are not in it.
    fn look_along(
        &self,
        room: &Room,
        coming: Option<(i64, Use, Stands)>,
    ) -> R<(Look, Option<Verdict>)> {
        // Each question of each turn reads its task and its project for itself.
        reading_once(|| self.looked_along(room, coming))
    }

    fn looked_along(
        &self,
        room: &Room,
        coming: Option<(i64, Use, Stands)>,
    ) -> R<(Look, Option<Verdict>)> {
        let limits = self.room_limits(room);
        let agents = self.agents();
        let mut using = self.using(room)?;
        if let Some((task_id, _, _)) = &coming {
            using.remove(task_id);
        }
        let running: Vec<Use> = using.into_values().collect();
        let mut starts = Vec::new();
        let mut entries: Vec<(Entry, Option<Held>)> = self
            .line_entries()?
            .into_iter()
            .filter(|e| !room.taking.contains_key(&e.task_id))
            .map(|mut e| {
                if let Some(on) = self.goes_on_at(&e) {
                    (e.account, e.goes_on) = (on, true);
                }
                starts.push(self.start_instead(&e));
                let held = self.line_held(&e);
                (e, held)
            })
            .collect();
        let want = |e: &Entry, held: bool| Want {
            takes: Use {
                account: Self::room_of_account(&agents, &e.account),
                builds: !e.access.read_only(),
            },
            // Talking waits for its model server alone, never for room.
            now: e.now || self.never_waits(e.task_id),
            held,
        };
        let stands: Vec<Stands> = entries.iter().map(|(e, _)| e.stands).collect();
        let walked = |mut wants: Vec<Want>| {
            let at = coming.clone().map(|(_, takes, its)| {
                let all = [stands.as_slice(), &[its]].concat();
                let last = in_order(&all).iter().position(|&i| i == stands.len());
                let at = last.filter(|_| !its.front).unwrap_or(0);
                wants.insert(
                    at,
                    Want {
                        takes,
                        now: false,
                        held: false,
                    },
                );
                at
            });
            let mut verdicts = walk(&limits, &running, &wants);
            let its = at.map(|at| verdicts.remove(at));
            (verdicts, its)
        };
        // A start has the place of the request before it only where there is room for it too: else that goes alone.
        if starts.iter().any(Option::is_some) {
            let either = entries.iter().zip(&starts).map(|((e, held), s)| match s {
                Some(start) => want(start, false),
                None => want(e, held.is_some()),
            });
            let (verdicts, _) = walked(either.collect());
            for ((entry, start), v) in entries.iter_mut().zip(starts).zip(verdicts) {
                if let Some(start) = start.filter(|_| v == Verdict::Goes) {
                    *entry = (start, None);
                }
            }
        }
        let wants = entries.iter().map(|(e, held)| want(e, held.is_some()));
        let (verdicts, its) = walked(wants.collect());
        let line = entries
            .into_iter()
            .zip(verdicts)
            .map(|((e, held), v)| (e, held, v))
            .collect();
        Ok((Look { line, limits }, its))
    }

    /// The accounts of the turns that wait in line.
    pub(super) fn accounts_in_line(&self) -> HashSet<String> {
        let line = self.line_entries().unwrap_or_default();
        line.into_iter().map(|e| e.account).collect()
    }

    /// A place for a turn that is about to start, under the start lock: the turn keeps what this gives until it is
    /// written. None when it has to wait ([`Engine::line_up`]). `builds`: its agent may build something, so it takes
    /// room on the machine; one that only reads does not, and one that tries things in a copy does.
    pub(super) fn place(
        self: &Arc<Self>,
        task_id: i64,
        account: &str,
        builds: bool,
        extra: &composer::Extra,
    ) -> R<Option<Taken>> {
        let mut room = lock(&self.room);
        let talks = self.never_waits(task_id);
        let takes = Use {
            account: Self::room_of_account(&self.agents(), account),
            builds: builds && !talks,
        };
        let waits = self.in_line(task_id);
        if extra.from_line && !waits {
            return Err(no(409, "it was taken out of the line"));
        }
        // Something else started a turn on a task that waits already: it waits at the same place. And nothing starts while
        // the model server it needs is off (`server_off.rs`).
        if waits && !extra.from_line || self.waits_for_server(task_id, account) {
            return Ok(None);
        }
        if !talks {
            let goes = if waits {
                let (look, _) = self.look_along(&room, None)?;
                look.line
                    .iter()
                    .find(|(e, ..)| e.task_id == task_id && e.behind == extra.over_ask)
                    .is_some_and(|(_, _, v)| *v == Verdict::Goes)
            } else if self.room_limits(&room).none() {
                true
            } else {
                let sql = format!("SELECT {UNDER_WAY} AS yes FROM (SELECT ?1 AS task_id) l");
                let of = self.db(|c| db::one(c, &sql, params![task_id]))?;
                let stands = Stands {
                    front: extra.front,
                    under_way: of.is_some_and(|r| r["yes"] == json!(1)),
                    since: now(),
                };
                let coming = Some((task_id, takes.clone(), stands));
                self.look_along(&room, coming)?.1 == Some(Verdict::Goes)
            };
            if !goes {
                return Ok(None);
            }
        }
        if takes.builds {
            room.built = Some(Instant::now());
        }
        room.taking.insert(task_id, takes);
        Ok(Some(Taken {
            engine: self.clone(),
            task_id,
        }))
    }

    /// Which cut a turn goes on from when it waits in line.
    fn cut_of(
        extra: &composer::Extra,
        paused: bool,
        began: bool,
    ) -> (&'static str, rest::AfterLimit) {
        match (&extra.after_limit, &extra.after_restart) {
            (Some(a), _) => ("limit", a.clone()),
            (_, Some(a)) if extra.after_pause => (agent_pause::PAUSE, a.clone()),
            // One that a restart held back began nothing that it could go on with.
            (_, Some(a)) if paused && !began && a.chain == 0 => ("", a.clone()),
            (_, Some(a)) => ("restart", a.clone()),
            _ => ("", rest::AfterLimit::default()),
        }
    }

    /// The turn waits in line, kept as what starts it later: a person's message as one that waits in the task, which
    /// they can still change; messages that woke the agent as waiting still; any other turn whole. A task has one
    /// place, which it keeps whatever comes to it meanwhile.
    pub(super) fn line_up(&self, w: &Waiting) -> R<()> {
        // One that was to start from the line and has no room after all: it is there still.
        if w.extra.over_ask {
            return Ok(());
        }
        if w.extra.from_line {
            self.db(|c| {
                db::exec(
                    c,
                    "UPDATE turn_line SET account = ?1, read_only = ?2, tries = ?3 WHERE task_id = ?4",
                    params![w.account, w.access.keeps_nothing(), w.access.tries(), w.task_id],
                )
            })?;
            return Ok(());
        }
        self.drop_left(w.task_id);
        let cut = w.extra.after_limit.is_some() || w.extra.after_restart.is_some();
        // It was under way: one a restart held back never began.
        let began = w.extra.after_limit.is_some() || cut && w.extra.front;
        let asks = w.extra.ask != writer::Ask::Nothing;
        let task = self.row("tasks", w.task_id).ok();
        let step = task.as_ref().map_or(String::new(), Self::step_of_turn);
        let pause = task.and_then(|task| {
            let anew = writer::put_anew(w.by, cut || w.extra.anew);
            self.paused_next(&task, w.extra, anew)
        });
        let paused = pause.is_some();
        // Whoever asks at once, before the next look along the line, knows it too.
        self.pause_found(w.task_id, pause);
        // So does the start of a step whose account rests.
        let rests = !asks
            && !began
            && w.by.starts_with("workflow:")
            && self.goes_after_rest(w.account).is_some();
        if asks {
            self.makes_way(w.task_id)?;
        } else if (paused || rests) && !began {
            self.cut_into_line(w.task_id)?;
        }
        let before = self.line_entry(w.task_id);
        // More than one turn of a task can wait (`turn_behind.rs`): behind what Workroom asks for itself, and while its
        // agent is paused.
        let first_stays = !asks
            && before.as_ref().is_some_and(|e| {
                turn_behind::is_ask(&e.row)
                    || !began
                        && (e.row["stopped"] != json!(0)
                            || turn_behind::goes_on(&e.row)
                                && (rests || self.entry_paused(e).is_some()))
            });
        // One of another step, or of this one run again, is told of anew: it may wait for another account.
        let anew = rests && before.as_ref().is_some_and(|e| e.text("step") != step);
        let had = before.as_ref().map_or("", |e| e.text("how"));
        let message = w.extra.queued.is_some() || w.extra.message;
        let how = if message {
            "message"
        } else if w.extra.woken.is_empty() {
            "turn"
        } else {
            "wake"
        };
        // What the person said is kept with the item, not with a step's turn that may never begin.
        let apart = w.extra.apart.as_deref();
        let own = apart.map_or((w.prompt, w.preface), |a| (a.prompt.as_str(), ""));
        let mut stored = apart.map_or(w.extra, |a| &a.extra).stored_whole();
        if message && apart.is_none() {
            stored["preface"] = json!(self.kept_with_message(w.task_id, own.1)?);
        }
        let stored = stored.to_string();
        let queued = match w.extra.queued {
            Some(q) => q,
            None if message => {
                self.db(|c| composer::queue_message(c, w.task_id, w.prompt, &stored, false))?
            }
            None => 0,
        };
        // A message goes after the turn that waits already, and one from another agent with it.
        let keeps = match how {
            "message" => had == "turn" || had == "message",
            "wake" => !had.is_empty(),
            _ => false,
        };
        if !keeps {
            // What Workroom asks for itself (files both sides changed, to combine) does not take the place of what
            // was to start: that waits behind it.
            let goes_behind = before.as_ref().map(|e| &e.row).filter(|row| {
                asks && had == "turn"
                    && !turn_behind::is_ask(row)
                    && !turn_behind::is_left(row, &step, &Value::Null)
            });
            let (again, cut) = Self::cut_of(w.extra, paused, began);
            // The step it is of: of none for a message, and for what Workroom asks for itself.
            let step = if how == "turn" && !asks {
                step.as_str()
            } else {
                ""
            };
            let principal = acting::acting_for().unwrap_or_default();
            let person = self.person_for(w.by, &principal, w.task_id);
            let pos = if w.extra.front {
                turn_behind::FRONT
            } else {
                turn_behind::BACK
            };
            let write = |c: &Connection| {
                db::exec(
                    c,
                    &format!("INSERT INTO turn_line (task_id, session_id, pos, since, how, account, read_only, queued, prompt, \
                       preface, request, by, principal, extra, again, chain, hop, person_id, tries) \
                     VALUES (?1, ?2, {pos}, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18) \
                     ON CONFLICT (task_id) DO UPDATE SET how = excluded.how, account = excluded.account, \
                       read_only = excluded.read_only, tries = excluded.tries, queued = excluded.queued, prompt = excluded.prompt, \
                       preface = excluded.preface, request = excluded.request, by = excluded.by, \
                       principal = excluded.principal, extra = excluded.extra, again = excluded.again, \
                       chain = excluded.chain, hop = excluded.hop, person_id = excluded.person_id"),
                    params![
                        w.task_id, w.sid, now(), how, w.account, w.access.keeps_nothing(), queued,
                        if how == "turn" { own.0 } else { "" }, own.1, w.extra.request, w.by,
                        principal, stored, again, cut.chain, cut.hop, person, w.access.tries()
                    ],
                )?;
                // It goes on with this turn, before anything else of the task.
                db::exec(
                    c,
                    "UPDATE turn_line SET anew = ?2, step = ?5, stopped = CASE WHEN ?3 THEN \
                       (SELECT COALESCE(MAX(id), 0) FROM turns WHERE session_id = ?4) ELSE 0 END WHERE task_id = ?1",
                    params![w.task_id, w.extra.anew, paused && began, w.sid, step],
                )
                .map(|_| ())
            };
            self.db(|c| {
                let tx = db::write_tx(c)?;
                if first_stays && how == "turn" {
                    turn_behind::write_behind_in(&tx, w.task_id, write)?;
                } else {
                    if let Some(row) = goes_behind {
                        turn_behind::put_behind_in(&tx, w.task_id, row)?;
                    } else if paused && began {
                        turn_behind::move_behind_in(&tx, w.task_id)?;
                    }
                    write(&tx)?;
                }
                if let Some(apart) = apart {
                    actions::keep_said(&tx, w.task_id, apart.said.clone())?;
                }
                if how == "wake" {
                    messages::woken_back_in(&tx, &w.extra.woken)?;
                }
                tx.commit().map_err(|e| format!("database: {e}"))
            })?;
        } else if how == "wake" {
            self.db(|c| messages::woken_back_in(c, &w.extra.woken))?;
        }
        if how == "wake" {
            w.extra.woken_back.store(true, Ordering::SeqCst);
        }
        // The line keeps a cut turn from here on: it is not started a second time.
        // One that waits for its account's reset still goes after what Workroom asks for in between (`writer.rs`).
        if w.extra.ask == writer::Ask::Nothing {
            self.drop_resume(w.task_id);
        } else {
            self.ask_taken_up(w.task_id);
        }
        // A turn Workroom starts again by itself leaves the task working in between.
        let working = self
            .row("tasks", w.task_id)
            .is_ok_and(|t| t["state"] == TaskState::Working);
        if working {
            self.set_task(w.task_id, TaskState::Idle, "");
        }
        if message && w.extra.queued.is_none() {
            let mut entry = json!({"queued": queued, "text": clip_clean(w.prompt, 2000), "attachments": w.extra.shown()});
            w.extra.count_marks(&mut entry);
            self.happened("person", "prompt.queue", &subject(w.task_id), entry);
        }
        if message {
            self.emit(
                w.task_id,
                0,
                "queue",
                json!({"queued": self.queued(w.task_id)?}),
            );
        }
        if before.is_none() || anew {
            let said = self
                .line_as_shown()
                .remove(&w.task_id)
                .unwrap_or(Value::Null);
            self.note(
                w.task_id,
                "workroom",
                "turn.line",
                json!({"session": w.sid, "for": said["for"], "ahead": said["ahead"], "account": w.account, "at": said["at"]}),
            );
            // What the person can do instead, where the item is now.
            let step_has_one = self
                .row("tasks", w.task_id)
                .is_ok_and(|t| self.step_names_agent(&t));
            // A turn its model server cut said so at its end.
            if w.extra.server_cuts > 0 && said["for"] == "server" {
                self.line_changed();
                return Ok(());
            }
            self.tell(
                w.task_id,
                w.sid,
                &format!(
                    "{}: {}{}",
                    said["words"].as_str().unwrap_or("Waiting for room"),
                    said["why"].as_str().unwrap_or(""),
                    goes_on_when(said["for"].as_str(), step_has_one),
                ),
            );
        } else if message || w.extra.for_person {
            self.let_go_for_person(w.task_id);
        }
        self.line_changed();
        Ok(())
    }

    /// A cut turn of the task that was to start again waits in the line as its first (`turn_behind.rs`): not one of a step
    /// that the item has left.
    pub(super) fn cut_into_line(&self, task_id: i64) -> R<()> {
        let account = self.agent_id(task_id);
        if self.drop_cut(task_id, true) {
            return Ok(());
        }
        self.db(|c| {
            let tx = db::write_tx(c)?;
            Self::cut_in_line(&tx, task_id, &account)?;
            tx.commit().map_err(|e| format!("database: {e}"))
        })
    }

    fn cut_in_line(c: &Connection, task_id: i64, account: &str) -> Result<(), String> {
        // As it is told when it starts again without a pause (`resume_tick`).
        let prompt = |row: &Value| {
            let text = |k: &str| row[k].as_str().unwrap_or("");
            let prompt = text("prompt").to_string();
            let whole = composer::Extra::stored_in(row).whole;
            if text("why") == "restart" && row["held"] != json!(1) && !whole {
                restart::told_cut_on_purpose(text("cut_why"), text("request"), prompt)
            } else {
                prompt
            }
        };
        turn_behind::cut_into_line_in(c, task_id, account, prompt).map(|_| ())
    }

    /// The start of a step's agent stands, in the step that writes its turn or before it waits: the person's own turn that
    /// was cut and is to start again waits behind it. Not where that start is refused: it goes on as it was to then.
    pub(super) fn own_behind(c: &Connection, task: i64, by: &str, on: &str) -> Result<(), String> {
        if by.starts_with("workflow:") && db::one(c, OWN_CUT, params![task])?.is_some() {
            turn_behind::write_behind_in(c, task, |c| Self::cut_in_line(c, task, on))?;
        }
        Ok(())
    }

    /// The same before that start waits or is held, or where it may be refused still (`stands`): one that has the task's
    /// place in the line already makes way in any case.
    pub(super) fn own_cut_behind(&self, task_id: i64, by: &str, stands: bool) -> R<()> {
        if stands && by.starts_with("workflow:") {
            let own = self.db(|c| db::one(c, OWN_CUT, params![task_id]))?;
            own.map_or(Ok(()), |_| self.cut_into_line(task_id))?;
        }
        let first = self.line_entry(task_id);
        if by.starts_with("workflow:") && first.is_some_and(|e| turn_behind::is_own_cut(&e.row)) {
            self.makes_way(task_id)?;
        }
        Ok(())
    }

    /// The turn before it is over for good, or has left the line with no turn: the task's next one that waits behind has
    /// its place now (`turn_behind.rs`). `follows`: asked by what follows a turn of the task, which nothing else waits for.
    pub(super) fn come_up(&self, task_id: i64, follows: bool) {
        self.drop_left(task_id);
        let busy = self.bringing_back(task_id)
            || !follows
                && (self.turn_to_follow(task_id) || lock(&self.following).contains_key(&task_id))
            || !matches!(self.running_session(task_id), Ok(None))
            || self.starting.under_way().iter().any(|(t, _)| *t == task_id);
        if busy {
            return;
        }
        let came = self.db(|c| {
            let tx = db::write_tx(c)?;
            let came = turn_behind::come_up_in(&tx, task_id)?;
            tx.commit().map_err(|e| format!("database: {e}"))?;
            Ok(came)
        });
        if came.is_ok_and(|came| came) {
            self.line_changed();
        }
    }

    /// The same for every task whose first has gone, as after a start of Workroom that a crash came before.
    fn behind_come_up(&self) {
        let free = self.db(|c| {
            db::rows(
                c,
                "SELECT DISTINCT task_id FROM turn_behind WHERE task_id NOT IN (SELECT task_id FROM turn_line)",
                [],
            )
        });
        for row in free.unwrap_or_default() {
            self.come_up(row["task_id"].as_i64().unwrap_or(0), false);
        }
    }

    /// The person gave the task to another account, whose room it waits for from now on, at the same place.
    pub(super) fn line_moved(&self, task_id: i64, account: &str) {
        let moved = self.db(|c| {
            db::exec(
                c,
                "UPDATE turn_line SET account = ?1 WHERE task_id = ?2",
                params![account, task_id],
            )
        });
        if moved.is_ok_and(|n| n > 0) {
            self.line_changed();
            self.line_soon();
        }
    }

    /// The task leaves the line. Whether it was in it.
    pub(super) fn leave_line(&self, task_id: i64) -> bool {
        let left = self
            .db(|c| {
                db::exec(
                    c,
                    "DELETE FROM turn_line WHERE task_id = ?1",
                    params![task_id],
                )
            })
            .is_ok_and(|n| n > 0);
        if left {
            self.pass_over(task_id, None);
            // A cut turn that waited here for room does not start any more (one that starts leaves with its turn).
            self.does_not_go_on(task_id);
            self.line_changed();
        }
        left
    }

    /// Whether a task waits in line only to send a message, not for a turn of its own.
    pub(super) fn in_line_for_a_message(&self, task_id: i64) -> bool {
        self.line_entry(task_id)
            .is_some_and(|e| e.text("how") == "message")
    }

    /// The person took back a message that waits: a task that waited in line only to send it waits no more.
    pub(super) fn line_message_dropped(&self, task_id: i64) -> R<()> {
        if self.in_line_for_a_message(task_id)
            && !self.message_goes(task_id)?
            && self.leave_line(task_id)
        {
            self.lead_after_line(task_id);
        }
        Ok(())
    }

    /// Whether a message waits in the task that its place in the line would send. One kept when the task was taken out of
    /// the line, or held back by a turn that failed, does not go: a place for it alone would never be given back.
    pub(super) fn message_goes(&self, task_id: i64) -> R<bool> {
        let its_own = self
            .line_entry(task_id)
            .and_then(|e| e.row["queued"].as_i64());
        let next = self.next_message(task_id, its_own.unwrap_or(0), false)?;
        Ok(next.is_some())
    }

    /// Start what has room now, in the line's order, in a thread of its own.
    pub(super) fn line_soon(&self) {
        // The other line, of finished work, is looked at at the same moments.
        self.finish_soon();
        self.pulls_soon();
        if self.starts_no_turns() {
            return;
        }
        let Some(me) = self.me.get().and_then(std::sync::Weak::upgrade) else {
            return;
        };
        me.left_go();
        me.behind_come_up();
        let (go, still) = me.line_next();
        if let Some((task_id, sid, words)) = still {
            me.say_still(task_id, sid, &words);
        }
        if go.is_empty() {
            return;
        }
        let ids: Vec<i64> = go.iter().map(|e| e.task_id).collect();
        let starter = me.clone();
        let started = std::thread::Builder::new()
            .name("turn-line".into())
            .spawn(move || {
                starting::side_by_side(go, |e| {
                    let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        starter.start_from_line(&e);
                    }));
                    lock(&starter.room).starting.remove(&e.task_id);
                    if ran.is_err() {
                        eprintln!(
                            "workroom: the start of task {} from the line hit a fault",
                            e.task_id
                        );
                    }
                });
            });
        if started.is_err() {
            lock(&me.room).starting.retain(|t| !ids.contains(t));
        }
    }

    /// Said once in the task's wait, a restart in between included: no error, and nothing that asks for the person.
    fn say_still(&self, task_id: i64, sid: i64, words: &str) {
        let first = self.db(|c| {
            db::exec(
                c,
                "UPDATE turn_line SET still_told = 1 WHERE task_id = ?1 AND still_told = 0",
                params![task_id],
            )
        });
        if first.is_ok_and(|n| n > 0) {
            self.tell(task_id, sid, words);
        }
    }

    /// The entries that have room now and no start under way, marked as being started; and the task, its session and the
    /// words when the first has waited for memory for longer than [`STILL`] and has not said so yet.
    fn line_next(&self) -> (Vec<Entry>, Option<(i64, i64, String)>) {
        let mut room = lock(&self.room);
        // Nothing starts before the person has agreed to what Workroom does: the line waits as it is.
        if self.line_entries().map_or(true, |l| l.is_empty()) || self.require_consent().is_err() {
            room.still = None;
            return (Vec::new(), None);
        }
        let Ok((look, _)) = self.look_along(&room, None) else {
            return (Vec::new(), None);
        };
        let first = look
            .line
            .iter()
            .find(|(_, _, v)| *v == Verdict::Waits(Short::Memory, 0))
            .map(|(e, _, _)| e);
        let waited = stood(&mut room.still, first.map(|e| e.task_id), Instant::now());
        let still = first
            .filter(|e| {
                waited > Duration::from_secs(minutes_waited(STILL))
                    && e.row["still_told"] == json!(0)
            })
            .map(|e| {
                (
                    e.task_id,
                    e.row["session_id"].as_i64().unwrap_or(0),
                    still_words(look.limits.memory, look.limits.free.unwrap_or(0)),
                )
            });
        let mut go = Vec::new();
        for (e, _, v) in look.line {
            if v == Verdict::Goes && self.stands_so(&e) && room.starting.insert(e.task_id) {
                go.push(e);
            }
        }
        (go, still)
    }

    /// Whether a turn of the line is there as the look read it. What held it may have ended after that, and have changed
    /// its row: the start of a paused agent has the turn take the agent as its file is now. Then the next look starts it,
    /// which whoever changes the line asks for.
    fn stands_so(&self, e: &Entry) -> bool {
        e.behind
            || self
                .line_entry(e.task_id)
                .is_some_and(|now| now.row == e.row)
    }

    fn start_from_line(self: &Arc<Self>, e: &Entry) {
        let task_id = e.task_id;
        // Nobody started the paused agent again where another takes its turn, which says so.
        let given = self.other_takes(task_id, &e.row) && self.stopped_given(task_id).is_ok();
        let given = given.then(|| self.line_entry(task_id)).flatten();
        let e = given.as_ref().unwrap_or(e);
        let own = turn_behind::is_own_cut(&e.row);
        if e.row["anew"] == json!(1) {
            // On another account now, whose room it waits for from here on: the next look along the line starts it.
            if let Some(account) = self.agent_anew(task_id, e.row["stopped"] != json!(0)) {
                self.line_moved(task_id, &account);
                return;
            }
        }
        let started = match e.text("how") {
            // Each says itself what went wrong, and leaves the line then.
            "message" => {
                self.send_from_line(
                    task_id,
                    e.row["queued"].as_i64().unwrap_or(0),
                    e.text("preface"),
                );
                return;
            }
            "wake" => self.wake(task_id, true).map_err(|why| no(409, why)),
            _ => {
                let cut = rest::AfterLimit {
                    chain: e.row["chain"].as_i64().unwrap_or(0),
                    hop: e.row["hop"].as_i64().unwrap_or(0),
                };
                let extra = composer::Extra {
                    preface: e.text("preface").to_string(),
                    request: e.text("request").to_string(),
                    after_limit: (e.text("again") == "limit").then(|| cut.clone()),
                    after_restart: ["restart", agent_pause::PAUSE, agent_pause::GIVEN]
                        .contains(&e.text("again"))
                        .then_some(cut),
                    after_pause: [agent_pause::PAUSE, agent_pause::GIVEN]
                        .contains(&e.text("again")),
                    anew: e.row["anew"] == json!(1),
                    from_line: true,
                    over_ask: e.behind,
                    step: if own { "" } else { e.text("step") }.to_string(),
                    ..composer::Extra::stored_in(&e.row)
                };
                let sid = e.row["session_id"].as_i64().unwrap_or(0);
                let start = || self.begin_turn_with(sid, e.text("prompt"), e.text("by"), extra);
                people::by(people::of(&e.row), || match e.text("principal") {
                    "" => start(),
                    p => acting::with_principal(p, start),
                })
            }
        };
        match started {
            // No room after all, or a restart was asked for meanwhile: it is in the line still, and nowhere else.
            Ok(IN_LINE | restart::HELD) => {}
            Ok(turn) => {
                self.asked_again_in(task_id, turn);
                if composer::Extra::stored_in(&e.row).server_cuts > 0 {
                    let words = "Workroom started the turn again that its model server had cut.";
                    self.tell(task_id, e.row["session_id"].as_i64().unwrap_or(0), words);
                }
                let words = match e.text("again") {
                    agent_pause::PAUSE => "You started its agent again: it goes on with the turn that the pause stopped.",
                    agent_pause::GIVEN => "You took it from the agent you had paused: it goes on with the turn that the pause stopped.",
                    _ => "",
                };
                if !words.is_empty() {
                    self.tell(task_id, e.row["session_id"].as_i64().unwrap_or(0), words);
                }
            }
            Err(why) => self.line_start_refused(task_id, e, &why),
        }
    }

    /// A turn from the line was refused: leave the line if it still holds this entry (holding a coordinator's news
    /// first so no reader sees it out of line and unheld), say why it failed, and look at the line and waiting news.
    fn line_start_refused(&self, task_id: i64, e: &Entry, why: &Refusal) {
        // Taken out of the line, or its task closed, while its start was under way: that was said then. Or what
        // Workroom asks for itself has its place now, and it waits behind that.
        let its = |now: &Value| {
            ["prompt", "stopped", "step"]
                .iter()
                .all(|k| now[k] == e.row[k])
        };
        let sid = e.row["session_id"].as_i64().unwrap_or(0);
        let (left, gave_up) = if e.behind {
            // The request it was to take the place of goes alone now.
            (self.drop_behind(task_id, turn_behind::is_steps_start), None)
        // Not where its conversation is gone: no later try finds it again.
        } else if line_again::tries_again(&e.row, e.behind) && self.row("sessions", sid).is_ok() {
            let Some(by_step) = self.line_again_refused(task_id, sid, &why.text, its) else {
                return;
            };
            (true, Some(by_step))
        } else {
            let owns = self.line_entry(task_id).is_some_and(|n| its(&n.row));
            // Hold news before leaving the line: `wake` has early refusals before `lead_was_refused` (such as
            // turned-off messaging), and holding it first prevents a race once the row is gone.
            if owns && e.text("how") == "wake" {
                self.lead_hold_waiting(task_id);
            }
            (owns && self.leave_line(task_id), None)
        };
        if !left {
            return;
        }
        self.consent_look_again(&why.text);
        self.line_start_failed(task_id, e, why, gave_up);
        self.line_soon();
        if e.text("how") != "wake" {
            self.lead_after_line(task_id);
        }
    }

    /// A turn of the line could not start: whoever waits for it hears, as when a start fails at once.
    fn line_start_failed(&self, task_id: i64, e: &Entry, why: &Refusal, gave_up: Option<bool>) {
        let sid = e.row["session_id"].as_i64().unwrap_or(0);
        let text = format!(
            "its turn in the line came, and it could not start: {}",
            why.text
        );
        let text = match gave_up {
            Some(_) => format!(
                "{}. Workroom has stopped trying",
                text.trim_end_matches('.')
            ),
            None => text,
        };
        // Another turn of the step waits behind it: the step goes on with that one.
        if self.flow_starts(task_id) && !self.step_waits_behind(task_id) && gave_up != Some(false) {
            self.flow_stuck(task_id, &self.with_goes_along(task_id, text));
        } else if self
            .row("tasks", task_id)
            .is_ok_and(|t| t["state"] == TaskState::New)
        {
            self.start_failed(task_id, sid, why);
        } else {
            let said = format!("After its wait in line, {text}.");
            let said = if gave_up == Some(true) {
                self.with_goes_along(task_id, said)
            } else {
                said
            };
            self.tell_failed(task_id, sid, &said);
        }
    }

    // ------------------------------------------------------------------ what the person does with the line

    fn waits_or_not_found(&self, task_id: i64) -> R<Entry> {
        self.row("tasks", task_id)?;
        self.line_entry(task_id)
            .ok_or_else(|| conflict("this task does not wait in line any more"))
    }

    /// The person lets one go first: it is the next to get what it waits for, in this line or in its workflow
    /// (`actions/room.rs`).
    pub fn line_first(&self, task_id: i64) -> R<Value> {
        if !self.in_line(task_id) && self.room_first(task_id)? {
            return self.task_view(task_id);
        }
        self.waits_or_not_found(task_id)?;
        self.db(|c| turn_behind::to_the_front_in(c, task_id))?;
        self.happened("person", "turn.line.first", &subject(task_id), json!({}));
        self.line_acted(task_id)
    }

    /// The person starts one now, whatever the limits say and whatever they keep of a plan. What else holds it still
    /// does.
    pub fn line_now(&self, task_id: i64) -> R<Value> {
        let e = self.waits_or_not_found(task_id)?;
        if let Some(held) = self
            .line_held(&e)
            .filter(|h| !["kept", "refused"].contains(&h.what))
        {
            return Err(conflict(format!("it cannot start now: {}", held.why)));
        }
        self.db(|c| {
            db::exec(
                c,
                "UPDATE turn_line SET now = 1 WHERE task_id = ?1",
                params![task_id],
            )?;
            line_again::clear_in(c, task_id).map(|_| ())
        })?;
        self.happened("person", "turn.line.now", &subject(task_id), json!({}));
        self.line_acted(task_id)
    }

    fn line_acted(&self, task_id: i64) -> R<Value> {
        self.line_changed();
        self.line_soon();
        self.task_view(task_id)
    }

    /// The person takes one out of the line: it does not start by itself any more.
    pub fn line_out(&self, task_id: i64) -> R<Value> {
        self.waits_or_not_found(task_id)?;
        if !self.out_of_line(task_id)? {
            return Err(conflict("this task has started already"));
        }
        self.task_view(task_id)
    }

    /// Take a task out of the line for the person, once no start of it is under way. False when it is not in it.
    pub(super) fn out_of_line(&self, task_id: i64) -> R<bool> {
        let left = {
            let _no_start = self.starting.of(task_id);
            // All that waits for the task goes, behind the first too.
            let behind = self.drop_stopped(task_id, |_| true);
            let left = self.leave_line(task_id) || behind;
            if left {
                // Kept in the task, and sent when the person says so or after the task's next turn.
                self.db(|c| {
                    db::exec(
                        c,
                        "UPDATE queued SET held = 1 WHERE task_id = ?1",
                        params![task_id],
                    )
                })?;
            }
            left
        };
        if !left {
            return Ok(false);
        }
        self.happened("person", "turn.line.out", &subject(task_id), json!({}));
        let kept = !self.queued(task_id)?.is_empty();
        let said = if kept {
            "You took it out of the line: it does not start by itself. Your message is kept and not sent."
        } else {
            "You took it out of the line: it does not start by itself."
        };
        self.tell(task_id, 0, &self.with_goes_along(task_id, said.to_string()));
        if self.flow_starts(task_id) {
            self.flow_stuck(task_id, "you took its agent's turn out of the line");
        }
        self.line_soon();
        Ok(true)
    }

    // ------------------------------------------------------------------ how it reads

    /// Every task that waits in line, with what is shown of it: `ahead` (how many before it wait for the same),
    /// `for` (`account`, `turns`, `memory`, or, for something else than room, `server`, `kept`, `paused`, `limit`, `refused` or `held`),
    /// and both in words. `at`: when it goes, for `limit` and `refused`, which the task tells as what it `waits` for (`waits.rs`).
    ///
    /// Every open page and every wait for a task asks this, so all who ask at the same time share one answer, and the
    /// look along the line, which reads the database many times, is made without the lock that turns start under: what
    /// is shown may be a moment behind a start that is under way, which shows itself as it is written.
    pub(super) fn line_as_shown(&self) -> HashMap<i64, Value> {
        self.line_shown.get(|| self.line_looked_at())
    }

    fn line_looked_at(&self) -> HashMap<i64, Value> {
        let room = lock(&self.room).clone();
        if self.line_entries().map_or(true, |l| l.is_empty()) {
            return HashMap::new();
        }
        let Ok((look, _)) = self.look_along(&room, None) else {
            return HashMap::new();
        };
        let agents = self.agents();
        look.line
            .iter()
            .enumerate()
            .map(|(i, (e, held, v))| {
                let (what, ahead, why) = match v {
                    Verdict::Goes => ("", 0, "there is room, and it is starting".to_string()),
                    Verdict::Held => held.as_ref().map_or_else(
                        || ("held", 0, String::new()),
                        |held| (held.what, 0, held.why.clone()),
                    ),
                    Verdict::Waits(short, ahead) => {
                        let what = match short {
                            Short::Account => "account",
                            Short::Turns => "turns",
                            Short::Memory | Short::Settling => "memory",
                        };
                        let mut why = self.short_words(*short, e, &look.limits, &agents);
                        if look.line.iter().take(i).any(|(b, _, v)| Self::passed(e, *short, b, *v, &agents)) {
                            why.push_str("; work that is under way goes first");
                        }
                        (what, *ahead, why)
                    }
                };
                let words = match v {
                    Verdict::Held if what == "server" => "Waiting for its model server".to_string(),
                    Verdict::Held if ["kept", "limit"].contains(&what) => {
                        "Waiting for a limit to reset".to_string()
                    }
                    Verdict::Held if what == "paused" => "Waiting for its agent".to_string(),
                    Verdict::Held if what == "refused" => "Waiting to try again".to_string(),
                    Verdict::Held => "Waiting in line".to_string(),
                    _ => format!("Waiting for room: {}", task_facts::place_words(ahead)),
                };
                let at = held.as_ref().and_then(|held| held.at);
                let view = json!({"for": what, "ahead": ahead, "words": words, "why": why, "since": e.row["since"], "at": at});
                (e.task_id, view)
            })
            .collect()
    }

    /// Whether the new task's turn `e`, which is `short` of room, waits behind `b` only because that is under way: `b`
    /// came after it, and by its verdict `v` has the room `e` needs now or waits for it too.
    fn passed(
        e: &Entry,
        short: Short,
        b: &Entry,
        v: Verdict,
        agents: &crate::settings::Agents,
    ) -> bool {
        let grouped = |x: &Entry| !x.stands.front && !x.now;
        let pos = |x: &Entry| x.row["pos"].as_i64();
        let on = |x: &Entry| Self::room_of_account(agents, &x.account);
        let same = match (short, v) {
            (_, Verdict::Held) => false,
            (Short::Account, Verdict::Goes | Verdict::Waits(Short::Account, _)) => on(b) == on(e),
            (Short::Account, _) | (_, Verdict::Waits(Short::Account, _)) => false,
            (_, Verdict::Waits(..)) => true,
            (_, Verdict::Goes) => !b.access.read_only(),
        };
        same && grouped(e)
            && grouped(b)
            && b.stands.under_way
            && !e.stands.under_way
            && pos(b) > pos(e)
    }

    fn short_words(
        &self,
        short: Short,
        e: &Entry,
        limits: &Limits,
        agents: &crate::settings::Agents,
    ) -> String {
        match short {
            Short::Account => {
                let place = Self::room_of_account(agents, &e.account);
                format!(
                    "{} takes {} at once",
                    self.account_name(&e.account),
                    turns_words(limits.accounts.get(&place).copied().unwrap_or(0))
                )
            }
            Short::Turns => format!("this machine runs {} at once", turns_words(limits.turns)),
            Short::Memory => format!(
                "another turn is running, and {} GB of memory must be free for one more: this computer reports {:.1} GB \
                 as free",
                limits.memory,
                limits.free.unwrap_or(0) as f64 / GB as f64
            ),
            Short::Settling => format!(
                "{} GB of memory must stay free, and a turn that has just started has not taken its own yet",
                limits.memory
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn on(account: &str) -> Use {
        Use {
            account: account.into(),
            builds: true,
        }
    }

    fn reads(account: &str) -> Use {
        Use {
            builds: false,
            ..on(account)
        }
    }

    fn wants(takes: &[Use]) -> Vec<Want> {
        takes
            .iter()
            .map(|takes| Want {
                takes: takes.clone(),
                now: false,
                held: false,
            })
            .collect()
    }

    fn limits(accounts: &[(&str, u64)], turns: u64) -> Limits {
        Limits {
            accounts: accounts.iter().map(|(a, n)| (a.to_string(), *n)).collect(),
            turns,
            ..Limits::default()
        }
    }

    use Short::{Account, Memory, Settling, Turns};
    use Verdict::{Goes, Held, Waits};

    #[test]
    fn with_no_limit_everything_goes() {
        assert!(limits(&[], 0).none());
        let line = wants(&[on("a"), on("a"), reads("b")]);
        assert_eq!(walk(&limits(&[], 0), &[on("a"), on("a")], &line), [Goes; 3]);
    }

    #[test]
    fn the_oldest_go_first_and_one_that_waits_for_another_limit_passes() {
        let l = limits(&[("qwen", 1)], 2);
        // Qwen is taken: the first two wait for it in their order, and the third, on another account, passes them.
        let line = wants(&[on("qwen"), on("qwen"), on("claude"), on("claude")]);
        assert_eq!(
            walk(&l, &[on("qwen")], &line),
            [Waits(Account, 0), Waits(Account, 1), Goes, Waits(Turns, 0)]
        );
        // Qwen comes free: the oldest has it, and nobody else.
        assert_eq!(
            walk(&l, &[], &line),
            [Goes, Waits(Account, 0), Goes, Waits(Turns, 0)]
        );
    }

    #[test]
    fn a_turn_that_only_reads_counts_on_its_account_and_not_on_the_machine() {
        let l = limits(&[("qwen", 1)], 1);
        assert_eq!(walk(&l, &[on("claude")], &wants(&[reads("qwen")])), [Goes]);
        assert_eq!(
            walk(&l, &[reads("qwen")], &wants(&[reads("qwen"), on("claude")])),
            [Waits(Account, 0), Goes]
        );
    }

    #[test]
    fn what_is_held_keeps_nobody_waiting_and_now_goes_past_every_limit() {
        let l = limits(&[], 1);
        let mut line = wants(&[on("a"), on("a"), on("a")]);
        line[0].held = true;
        assert_eq!(walk(&l, &[], &line), [Held, Goes, Waits(Turns, 0)]);
        line[2].now = true;
        assert_eq!(walk(&l, &[on("b")], &line), [Held, Waits(Turns, 0), Goes]);
    }

    #[test]
    fn with_little_memory_none_goes_beside_another_and_with_enough_one_after_another() {
        let mut l = Limits {
            memory: 8,
            free: Some(6 * GB),
            ..Limits::default()
        };
        let line = wants(&[on("a"), reads("a"), on("b")]);
        assert_eq!(
            walk(&l, &[on("c")], &line),
            [Waits(Memory, 0), Goes, Waits(Memory, 1)]
        );
        l.free = Some(9 * GB);
        assert_eq!(walk(&l, &[], &line), [Goes, Goes, Waits(Settling, 0)]);
        l.settling = true;
        assert_eq!(walk(&l, &[], &line)[0], Waits(Settling, 0));
        // What cannot be read holds nothing up.
        l = Limits {
            free: None,
            settling: false,
            ..l
        };
        assert_eq!(walk(&l, &[], &line)[0], Goes);
    }

    #[test]
    fn one_alone_goes_whatever_memory_is_free_and_no_limit_by_number_gives_way() {
        let mut l = Limits {
            memory: 8,
            free: Some(0),
            ..limits(&[("qwen", 1)], 0)
        };
        let two = wants(&[on("a"), on("b")]);
        assert_eq!(walk(&l, &[], &two), [Goes, Waits(Memory, 0)]);
        // What only reads or talks does not count on the machine, so nothing runs that the first could wait for.
        assert_eq!(walk(&l, &[reads("c")], &two), [Goes, Waits(Memory, 0)]);
        // Held at the front, a task leaves the place to the next.
        let mut held = two.clone();
        held[0].held = true;
        assert_eq!(walk(&l, &[], &held), [Held, Goes]);
        // The pause between two starts holds for one alone too.
        l.settling = true;
        assert_eq!(
            walk(&l, &[], &two),
            [Waits(Settling, 0), Waits(Settling, 1)]
        );
        l.settling = false;
        // An account that is full stays full, though what fills it only reads; the next one goes in its place.
        let line = wants(&[on("qwen"), on("a")]);
        assert_eq!(walk(&l, &[reads("qwen")], &line), [Waits(Account, 0), Goes]);
        // And so does the machine, with all the memory there is.
        l.turns = 1;
        assert_eq!(walk(&l, &[], &two), [Goes, Waits(Turns, 0)]);
        l.free = Some(99 * GB);
        assert_eq!(
            walk(&l, &[on("c")], &two),
            [Waits(Turns, 0), Waits(Turns, 1)]
        );
    }

    #[test]
    fn a_turn_that_started_is_given_15_seconds_to_take_its_memory() {
        assert_eq!(check_line::settle(), Duration::from_secs(15));
    }

    #[test]
    fn the_wait_for_memory_is_counted_for_the_first_in_line_alone() {
        let start = Instant::now();
        let at = |s| start + Duration::from_secs(s);
        let mut still = None;
        assert_eq!(stood(&mut still, Some(1), at(0)).as_secs(), 0);
        assert_eq!(stood(&mut still, Some(1), at(601)).as_secs(), 601);
        // Another one is first now: its own wait begins.
        assert_eq!(stood(&mut still, Some(2), at(700)).as_secs(), 0);
        // Nobody waited for memory in between.
        assert_eq!(stood(&mut still, None, at(800)).as_secs(), 0);
        assert_eq!(stood(&mut still, Some(2), at(900)).as_secs(), 0);
    }

    #[test]
    fn the_words_of_a_long_wait_name_both_numbers_and_the_setting() {
        let said = still_words(8, 5 * GB + 6 * GB / 10);
        for part in [
            "more than 10 minutes",
            "8 GB must be free",
            "this computer reports 5.6 GB as free",
            "other programs on this computer",
            crate::settings::setting(crate::settings::MACHINE_FREE_MEMORY)
                .unwrap()
                .label,
        ] {
            assert!(said.contains(part), "{part}: {said}");
        }
    }

    // The same with a real engine and its database.

    fn engine(name: &str, limits: &str) -> (testdir::TestDir, Arc<Engine>) {
        let dir = testdir::TestDir::new("wr", name);
        let engine = crate::engine::tests::engine_in(&dir, limits);
        (dir, engine)
    }

    fn task(e: &Engine) -> (i64, i64) {
        e.db(|c| {
            let p = {
                static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
                let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                project_folder::for_a_test(c, "p", &format!("/nonexistent/{n}"))
            }?;
            let t = db::insert(
                c,
                "INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (?1, 't', 'p', 'idle', 1)",
                params![p],
            )?;
            let s = db::insert(
                c,
                "INSERT INTO sessions (task_id, role, agent, state, created_ts) VALUES (?1, 'author', 'claude', 'idle', 1)",
                params![t],
            )?;
            Ok((t, s))
        })
        .unwrap()
    }

    fn line_up(
        e: &Engine,
        (task_id, sid): (i64, i64),
        prompt: &str,
        by: &str,
        extra: composer::Extra,
    ) {
        e.line_up(&Waiting {
            sid,
            task_id,
            prompt,
            by,
            preface: "",
            extra: &extra,
            account: &e.agent_id(task_id),
            access: Access::Writes,
        })
        .unwrap();
    }

    fn order(e: &Engine) -> Vec<i64> {
        e.line_entries()
            .unwrap()
            .iter()
            .map(|x| x.task_id)
            .collect()
    }

    /// The agents are read with locks held, and any read may be the first to see a changed settings file: what the
    /// change sets off must not wait for a lock its reader has. First the line's own look, with a task in it whose
    /// account becomes another program; then a read under each lock there is, but the three it takes itself.
    #[test]
    fn a_changed_settings_file_is_read_under_any_lock() {
        const NAME: &str =
            "engine::turn_line::tests::a_changed_settings_file_is_read_under_any_lock";
        const INNER: &str = "WORKROOM_TEST_READ_UNDER_LOCKS";
        if std::env::var_os(INNER).is_none() {
            // In a process of its own: where the settings file is comes from the environment, and a read that never
            // comes back ends with the process.
            let dir = testdir::TestDir::new("wr", "read-under-locks");
            let ran = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", NAME, "--nocapture"])
                .env(INNER, "1")
                .env("WORKROOM_CONFIG", dir.join("settings.toml"))
                .env("HOME", dir.join("me"))
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&ran.stdout);
            assert!(
                ran.status.success() && said.contains("1 passed"),
                "{said}\n{}",
                String::from_utf8_lossy(&ran.stderr)
            );
            return;
        }
        let file = crate::settings::file_path().unwrap();
        let dir = file.parent().unwrap().to_path_buf();
        // The account `a` runs `kind`, and a tool is as it was with that kind.
        let put = |kind: &str| {
            let text = format!(
                "[agent]\nprogram = \"/bin/true\"\nkinds = \"a\"\n[accounts.a]\nkind = \"{kind}\"\n\
                 program = \"/bin/true\"\nlogin_dir = \"{}\"\n[mcp.tool]\ncommand = \"/opt/{kind}\"\n",
                dir.join("me/a").display()
            );
            std::fs::write(&file, text).unwrap();
        };
        put("claude");
        let settings = crate::settings::Settings::load().unwrap();
        let e = crate::engine::tests::engine_with(&dir, &settings, Some(&dir.join("me")));
        let (t, sid) = task(&e);
        e.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET kind = 'a', runs_program = 'claude', model = 'opus' WHERE id = ?1",
                params![t],
            )
        })
        .unwrap();
        line_up(&e, (t, sid), "go on", "person", composer::Extra::default());

        // `look` in a thread of its own, which has to come back.
        fn comes_back<T: Send + 'static>(
            e: &Arc<Engine>,
            what: &str,
            look: impl FnOnce(&Engine) -> T + Send + 'static,
        ) -> T {
            let (tell, told) = std::sync::mpsc::channel();
            let e = e.clone();
            std::thread::spawn(move || tell.send(look(&e)));
            told.recv_timeout(Duration::from_secs(20))
                .unwrap_or_else(|_| panic!("{what}: the read never came back"))
        }
        assert!(comes_back(&e, "before the edit", |e| e.line_as_shown()).contains_key(&t));
        put("copilot");
        assert!(comes_back(&e, "the line's look", |e| e.line_as_shown()).contains_key(&t));
        // The task is settled all the same, once, and waits at its place.
        let since = Instant::now();
        let notes = || {
            e.db(|c| {
                db::rows(
                    c,
                    "SELECT data FROM events WHERE task_id = ?1 AND kind = 'note' AND data LIKE '%now runs%'",
                    params![t],
                )
            })
            .unwrap()
            .len()
        };
        while notes() == 0 && since.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(20));
        }
        let row = e.row("tasks", t).unwrap();
        assert_eq!(
            (&row["runs_program"], &row["model"], notes()),
            (&json!("copilot"), &json!(""), 1)
        );
        assert_eq!(order(&e), [t]);

        let mut kind = "copilot";
        macro_rules! read_under {
            ($($name:literal: $lock:expr),* $(,)?) => {$({
                kind = if kind == "copilot" { "claude" } else { "copilot" };
                // An "always allow" for the tool, so that the record has something to say of its change.
                e.db(|c| {
                    db::exec(
                        c,
                        "INSERT INTO rules (task_id, tool, created_ts) VALUES (?1, 'mcp__tool__x', 1)",
                        params![t],
                    )
                })
                .unwrap();
                let held = $lock;
                put(kind);
                let runs = comes_back(&e, concat!("under ", $name), |e| {
                    e.agent_of_kind("/nonexistent", "a").map(|a| who_runs::program_of(&a))
                });
                assert_eq!(runs.as_deref(), Some(kind), "under {}", $name);
                drop(held);
            })*};
        }
        read_under! {
            "starting": e.starting.any(),
            "room": lock(&e.room),
            "hub": lock(&e.hub),
            "offers": lock(&e.offers),
            "offered": lock(&e.offered),
            "awaiting": lock(&e.awaiting),
            "live": lock(&e.live),
            "bringing": lock(&e.bringing),
            "restarting": lock(&e.restarting),
            "retried": lock(&e.retried),
            "refusal_told": lock(&e.refusal_told),
            "cut_off_told": lock(&e.cut_off_told),
            "verified": lock(&e.verified),
            "record_checked": lock(&e.record_checked),
            "consent_word": lock(&e.consent_word),
            "checking": lock(&e.checking),
            "keeping": lock(&e.keeping),
            "following": lock(&e.following),
            "seeding": lock(&e.seeding),
            "ready": lock(&e.ready),
            "flowing": lock(&e.flowing),
            "commands": lock(&e.commands),
            "paused_looks": lock(&e.paused_looks),
            "making": lock(&e.making),
            "intake": lock(&e.intake),
            "firing": lock(&e.firing),
            "backup_next": lock(&e.backup_next),
            "tidied": lock(&e.tidied),
            "lead_settling": lock(&e.lead_settling),
            "after_looking": lock(&e.after_looking),
            "note_changes": lock(&e.note_changes),
            "SAVING_SETTINGS": lock(&settings_page::SAVING_SETTINGS),
            "SAVING_ORG_FILES": lock(&agents_page::SAVING_ORG_FILES),
        }
    }

    #[test]
    fn of_many_that_race_for_the_last_place_one_gets_it() {
        let (_dir, e) = engine("turn-line-race", "[machine]\nturns = \"1\"\n");
        let tasks: Vec<i64> = (0..8).map(|_| task(&e).0).collect();
        let got: Vec<Taken> = std::thread::scope(|s| {
            let asked: Vec<_> = tasks
                .iter()
                .map(|t| {
                    let e = &e;
                    s.spawn(move || {
                        e.place(*t, &e.agent_id(*t), true, &composer::Extra::default())
                            .unwrap()
                    })
                })
                .collect();
            asked
                .into_iter()
                .filter_map(|a| a.join().unwrap())
                .collect()
        });
        assert_eq!(got.len(), 1);
        let had = got[0].task_id;
        let other = *tasks.iter().find(|t| **t != had).unwrap();
        let ask = |t: i64, reads: bool| {
            e.place(t, "claude", !reads, &composer::Extra::default())
                .unwrap()
                .is_some()
        };
        assert!(
            !ask(other, false),
            "the place is taken while the start goes on"
        );
        assert!(ask(other, true), "one that only reads needs none");
        // The start failed: its place is given back.
        drop(got);
        assert!(ask(other, false));
    }

    #[test]
    fn a_task_keeps_its_one_place_whatever_comes_to_it() {
        let (_dir, e) = engine("turn-line-place", "[machine]\nturns = \"1\"\n");
        let (a, b, cut) = (task(&e), task(&e), task(&e));
        let plain = composer::Extra::default;
        line_up(&e, a, "the workflow's words", "workflow:o/w", plain());
        line_up(&e, b, "b", "workflow:o/w", plain());
        assert_eq!(order(&e), [a.0, b.0]);
        // A message the person writes meanwhile waits in the task, behind the turn that waits.
        let message = composer::Extra {
            message: true,
            ..plain()
        };
        line_up(&e, a, "and this", "person", message);
        let entry = e.line_entry(a.0).unwrap();
        assert_eq!(
            (entry.text("how"), entry.text("prompt")),
            ("turn", "the workflow's words")
        );
        assert_eq!(e.queued(a.0).unwrap()[0]["text"], "and this");
        // What Workroom asks for goes first, and the turn that waited stands behind it, with its own words.
        let ask = composer::Extra {
            ask: writer::Ask::Combine,
            ..plain()
        };
        line_up(&e, a, "Combine these files.", "workroom", ask);
        let entry = e.line_entry(a.0).unwrap();
        assert_eq!(
            (entry.text("prompt"), entry.text("by")),
            ("Combine these files.", "workroom")
        );
        let behind = e.turns_behind(a.0);
        assert_eq!(
            (behind.len(), &behind[0]["prompt"]),
            (1, &json!("the workflow's words"))
        );
        assert_eq!(order(&e), [a.0, b.0]);
        // One a restart cut was under way before them.
        let restarted = composer::Extra {
            after_restart: Some(rest::AfterLimit { chain: 3, hop: 1 }),
            front: true,
            ..plain()
        };
        line_up(&e, cut, "go on", "person", restarted);
        assert_eq!(order(&e), [cut.0, a.0, b.0]);
        let said = e.line_as_shown();
        assert_eq!(said[&b.0]["words"], "Waiting for room: 1 ahead of it");
        assert_eq!(said[&b.0]["why"], "this machine runs 1 turn at once");
        // Closed, it is out of the line.
        e.set_task(a.0, TaskState::Discarded, "");
        assert_eq!(order(&e), [cut.0, b.0]);
    }

    /// A look reads a task once (`read_once.rs`), and not where its workflow may have let it go since.
    #[test]
    fn what_a_workflow_wrote_during_a_look_holds_the_turn_in_that_look() {
        let (_dir, e) = engine("turn-line-once", "");
        let item = task(&e);
        let wakes = composer::Extra {
            woken: vec![json!(1)],
            ..Default::default()
        };
        line_up(&e, item, "answer", "workroom", wakes);
        let entry = e.line_entry(item.0).unwrap();
        assert_eq!(entry.text("how"), "wake");
        let held = |flow: &str| {
            let set = |flow: &str| {
                let sql = "UPDATE tasks SET flow = ?1 WHERE id = ?2";
                e.db(|c| db::exec(c, sql, params![flow, item.0])).unwrap();
            };
            set("");
            reading_once(|| {
                assert!(e.line_held(&entry).is_none());
                set(flow);
                e.line_held(&entry).map(|held| held.why)
            })
        };
        let waits = held(r#"{"waiting": "asked", "why": "Is this right?"}"#);
        assert_eq!(waits.unwrap(), "its workflow waits for you first");
        let command = held(r#"{"running": {"action": "run_command", "waits": true}}"#);
        assert_eq!(command.unwrap(), "its workflow is acting on it");
    }

    #[test]
    fn a_task_whose_turn_is_being_started_is_at_work_and_no_more_in_line() {
        let (_dir, e) = engine("turn-line-starts", "[machine]\nturns = \"1\"\n");
        let (a, b) = (task(&e), task(&e));
        for t in [a, b] {
            line_up(&e, t, "work", "person", composer::Extra::default());
        }
        // Its turn takes the room there is, and its row stays in the line until the turn is written.
        lock(&e.room).taking.insert(a.0, on("claude"));
        let state = e.state().unwrap();
        // The other stands in the line still, with what holds all of them here: nobody accepted "Before you start".
        for (t, word) in [(a, "working"), (b, "before_you_start")] {
            let of = state["tasks"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["id"] == t.0);
            assert_eq!(of.unwrap()["move"]["why"], word, "as the page reads it");
            assert_eq!(e.standing_word(t.0), word, "as the command does");
        }
    }

    #[test]
    fn what_the_person_keeps_of_a_plan_holds_only_the_turns_they_did_not_ask_for() {
        let (_dir, e) = engine("turn-line-kept", "keep_for_me = \"claude=20\"\n");
        let plain = composer::Extra::default;
        let tells = |quotas: Value| {
            let usage = json!({ "quotas": quotas });
            e.plan_told("claude", &json!({}), &usage, e.plans_void());
        };
        let reads = |t: (i64, i64), key: &str| {
            let said = e.line_as_shown().remove(&t.0).unwrap();
            said[key].as_str().unwrap().to_string()
        };
        tells(json!([
            {"name": "5-hour limit", "used_percent": 37.0, "resets": "2099-01-01T00:00:00Z"},
            {"name": "Weekly limit", "used_percent": 85.0, "resets": "2099-01-08T00:00:00Z"}]));
        let (step, wake, theirs, cut) = (task(&e), task(&e), task(&e), task(&e));
        line_up(&e, step, "work", "workflow:o/w", plain());
        acting::with_principal("message:3", || {
            line_up(&e, wake, "answer", "workroom", plain())
        });
        acting::with_principal("person", || {
            line_up(&e, theirs, "work", "workflow:o/w", plain())
        });
        let goes_on = composer::Extra {
            front: true,
            ..plain()
        };
        line_up(&e, cut, "go on", "workflow:o/w", goes_on);
        assert_eq!(
            [step, wake, theirs, cut].map(|t| reads(t, "for")),
            ["kept", "kept", "", ""]
        );
        let why = reads(step, "why");
        assert!(
            why.contains("the last 20% of")
                && why.contains("“Weekly limit” is 85% used")
                && why.contains("when the limit resets, "),
            "{why}"
        );
        // Another agent that asks it is told until when, and by the row alone.
        assert!(e.kept_in_line(wake.0).is_some() && e.kept_in_line(theirs.0).is_none());
        // One model's own limit holds the turns on it, and those whose model is not known.
        tells(
            json!([{"name": "Weekly limit, Opus", "used_percent": 85.0, "for": {"model": "Opus"}}]),
        );
        let on = |t: (i64, i64), model: &str| {
            let sql = "UPDATE tasks SET model = ?1 WHERE id = ?2";
            e.db(|c| db::exec(c, sql, params![model, t.0])).unwrap();
        };
        on(step, "sonnet");
        assert_eq!([step, wake].map(|t| reads(t, "for")), ["", "kept"]);
        on(step, "claude-opus-5-6");
        assert_eq!(reads(step, "for"), "kept");
        // What the person asks of a held task lets its turn go, and so does "Start it now anyway"; nothing else does.
        e.let_go_for_person(step.0);
        e.line_now(wake.0).unwrap();
        assert_eq!([step, wake].map(|t| reads(t, "for")), ["", ""]);
        assert_eq!(
            [step, wake].map(|t| e.line_entry(t.0).unwrap().now),
            [false, true]
        );
        // What Workroom asks for before it, for something the person pressed, does too.
        let combine = |t: (i64, i64), for_person: bool| {
            let extra = composer::Extra {
                ask: writer::Ask::Combine,
                for_person,
                ..plain()
            };
            line_up(&e, t, "Combine these.", "workroom", extra);
        };
        let (agents, pressed) = (task(&e), task(&e));
        for t in [agents, pressed] {
            line_up(&e, t, "work", "workflow:o/w", plain());
        }
        combine(agents, false);
        combine(pressed, true);
        assert_eq!([agents, pressed].map(|t| reads(t, "for")), ["kept", ""]);
        let new = task(&e);
        combine(new, true);
        assert_eq!(reads(new, "for"), "");
    }

    #[test]
    fn a_held_turn_goes_on_with_the_next_account_that_can_take_it_and_else_waits() {
        let server = |id: &str, port: u16| {
            format!("[accounts.{id}]\nkind = \"claude\"\nbase_url = \"http://127.0.0.1:{port}\"\nmodel = \"qwen\"\n")
        };
        let plan =
            |id: &str| format!("[accounts.{id}]\nkind = \"claude\"\nlogin_dir = \"~/{id}\"\n");
        let settings = format!(
            "kinds = \"claude,off,b,c,mine\"\nfallback = \"claude,unoffered,off,b,c,mine\"\nkeep_for_me = \"claude=20,b=20\"\n\
             kept_goes_on = \"on\"\n{}{}{}{}{}",
            plan("unoffered"),
            plan("b"),
            plan("c"),
            server("off", 8011),
            server("mine", 8010)
        );
        let (_dir, e) = {
            let dir = testdir::TestDir::new("wr", "turn-line-goes-on");
            let e = crate::engine::tests::engine_at_home(&dir, &settings);
            (dir, e)
        };
        let plain = composer::Extra::default;
        let uses = |account: &str, percent: f64| {
            let usage = json!({"quotas": [{"name": "Weekly limit", "used_percent": percent, "resets": "2099-01-08T00:00:00Z"}]});
            e.plan_told(account, &json!({}), &usage, e.plans_void());
        };
        let rests = |account: &str, until: i64| {
            let sql = "INSERT OR REPLACE INTO account_rest (account, until, kind, since) VALUES (?1, ?2, '', 1)";
            e.db(|c| db::exec(c, sql, params![account, until])).unwrap();
        };
        let goes = |t: (i64, i64)| e.goes_on_at(&e.line_entry(t.0).unwrap());
        let on = |account: &str| Some(account.to_string());
        let reads = |t: (i64, i64)| {
            let all = waits::HoldsAll::default();
            let view = e.line_view(&all);
            view[&t.0]["for"].as_str().unwrap().to_string()
        };
        let lines_up = || {
            let t = task(&e);
            line_up(&e, t, "work", "workflow:o/w", plain());
            t
        };
        uses("claude", 85.0);
        let (step, tried, local) = (lines_up(), lines_up(), lines_up());
        let theirs = task(&e);
        acting::with_principal("person", || {
            line_up(&e, theirs, "work", "workflow:o/w", plain())
        });
        // One that is not offered is passed over, and one whose server is off.
        assert_eq!(goes(step), on("off"));
        let stands = model_server::Stands::Off;
        e.servers_off.found("http://127.0.0.1:8011", stands, now());
        assert_eq!([goes(step), goes(theirs)], [on("b"), None]);
        assert_eq!(reads(step), "");
        // What holds it is known still, so it is no combining; who writes to it is told of room, not of a reset.
        assert!(e.held_in_line(step.0).is_some() && e.kept_in_line(step.0).is_none());
        assert!(!e.combines_when_room(step.0));
        // An attempt is compared with the others, and a turn on a server of the person's own has nothing that holds it.
        e.db(|c| {
            c.execute_batch(&format!(
                "INSERT INTO tries (id, project_id, title, base_sha, created_ts) VALUES (9, 1, 't', '', 1);
                 INSERT INTO attempts (task_id, try_id, place) VALUES ({}, 9, 1);
                 UPDATE tasks SET kind = 'mine' WHERE id = {}",
                tried.0, local.0
            ))
            .map_err(|e| e.to_string())
        })
        .unwrap();
        assert_eq!([goes(tried), goes(local)], [None, on("mine")]);
        assert!(e.kept_goes_on(local.0, "mine", "").is_none());
        // A resting one is passed over, and one past its own kept part, down to a server of the person's own.
        rests("b", now() + 900);
        assert_eq!(goes(step), on("c"));
        rests("b", 1);
        uses("b", 90.0);
        assert_eq!(goes(step), on("c"));
        // Its own account rests and the next is past its kept part: the one after, and the rest is the reason.
        rests("claude", now() + 900);
        let moved = e.kept_goes_on(step.0, "claude", "").unwrap();
        assert!(
            (
                moved.to.as_str(),
                moved.kept.is_none(),
                moved.until.is_some()
            ) == ("c", true, true)
        );
        rests("claude", 1);
        rests("c", now() + 900);
        assert_eq!(goes(step), on("mine"));
        // A refused one is passed over while the turn stands in the line.
        e.pass_over(step.0, Some("mine"));
        assert_eq!((goes(step), reads(step).as_str()), (None, "kept"));
        assert!(e.kept_in_line(step.0).is_some() && !e.combines_when_room(step.0));
        // "Start it now anyway" is for its own account.
        e.line_now(step.0).unwrap();
        assert_eq!(goes(step), None);
        e.out_of_line(step.0).unwrap();
        assert!(e.passed_over(step.0).is_empty());
    }

    /// A move by hand takes the old step's turn out of the line, and nothing else.
    #[test]
    fn a_step_that_is_left_by_hand_leaves_its_messages_and_not_its_turn() {
        let (_dir, e) = engine("turn-line-left", "[machine]\nturns = \"1\"\n");
        let plain = composer::Extra::default;
        let (silent, starts) = (json!({}), json!({"on": {"enter": ["start_agent"]}}));
        let how = |t: (i64, i64)| e.line_entry(t.0).map(|x| x.text("how").to_string());
        let [turn, over, behind, wake, combine] = [(); 5].map(|()| task(&e));
        for t in [turn, over, behind] {
            line_up(&e, t, "the old step's words", "workflow:o/w", plain());
        }
        let message = composer::Extra {
            message: true,
            ..plain()
        };
        line_up(&e, behind, "for whoever is next", "person", message);
        let ask = composer::Extra {
            ask: writer::Ask::Combine,
            ..plain()
        };
        line_up(&e, combine, "Combine these.", "workroom", ask);
        line_up(&e, wake, "answer", "workroom", plain());
        let sql = "UPDATE turn_line SET how = 'wake' WHERE task_id = ?1";
        e.db(|c| db::exec(c, sql, params![wake.0])).unwrap();
        for t in [turn, behind, wake, combine] {
            e.turn_stays_behind(t.0, &silent).unwrap();
        }
        e.turn_stays_behind(over.0, &starts).unwrap();
        assert_eq!(how(turn), None);
        assert_eq!(
            [over, behind, wake, combine].map(|t| how(t).unwrap()),
            ["turn", "message", "wake", "turn"]
        );
        let its = e.line_entry(behind.0).unwrap();
        assert_eq!(its.row["queued"], e.queued(behind.0).unwrap()[0]["id"]);
        assert_eq!(its.text("prompt"), "");
        // What an Update asks goes before the turn that waited: it stays, as the person's.
        let update = task(&e);
        line_up(&e, update, "the step's words", "workflow:o/w", plain());
        let ask = composer::Extra {
            ask: writer::Ask::Combine,
            for_person: true,
            ..plain()
        };
        line_up(&e, update, "Combine these.", "workroom", ask);
        e.turn_stays_behind(update.0, &silent).unwrap();
        let its = e.line_entry(update.0).unwrap();
        assert_eq!(
            (its.text("prompt"), its.text("by")),
            ("Combine these.", "workroom")
        );
        assert_eq!(
            composer::Extra::stored_in(&its.row).ask,
            writer::Ask::Combine
        );
        assert!(kept_for_me::row_of_person(&its.row));
    }

    #[test]
    fn a_turn_held_for_a_restart_is_kept_in_one_place_and_takes_no_room() {
        let (_dir, e) = engine("turn-line-held", "[machine]\nturns = \"1\"\n");
        let (a, b, c) = (task(&e), task(&e), task(&e));
        let plain = composer::Extra::default;
        let hold = |t: (i64, i64), text: &str, extra: composer::Extra| {
            let row = e.row("tasks", t.0).unwrap();
            e.hold_turn(t.1, &row, text, "workroom", &extra).unwrap()
        };
        line_up(&e, a, "a", "workflow:o/w", plain());
        // On its way from the line when the restart was asked for: it stays there, and is not kept a second time.
        let from_line = composer::Extra {
            from_line: true,
            ..plain()
        };
        assert_eq!(hold(a, "a", from_line), restart::HELD);
        assert!(e.in_line(a.0) && !e.turn_held(a.0));
        // What comes for a task of the line waits with it, at its place, and the turn that waited there behind it.
        let ask = composer::Extra {
            ask: writer::Ask::Combine,
            ..plain()
        };
        assert_eq!(hold(a, "Combine these.", ask), IN_LINE);
        assert!(!e.turn_held(a.0));
        let entry = e.line_entry(a.0).unwrap();
        assert_eq!(entry.text("prompt"), "Combine these.");
        assert!(e.db(|c| turn_behind::start_waits_in(c, a.0)).unwrap());
        // One held outside the line, with what the coordinator handed on, is no turn that runs: its room is free.
        let by_lead = composer::Extra {
            by_lead: true,
            ..plain()
        };
        assert_eq!(hold(b, "b", by_lead), restart::HELD);
        assert!(e.turn_held(b.0) && !e.in_line(b.0));
        let row = e
            .db(|c| db::one(c, "SELECT extra FROM resume_after_limit", []))
            .unwrap()
            .unwrap();
        assert!(composer::Extra::whole_in(&row).by_lead);
        e.leave_line(a.0);
        assert!(e.place(c.0, "claude", true, &plain()).unwrap().is_some());
    }

    #[test]
    fn a_failed_check_that_waited_and_was_never_sent_uses_no_round() {
        let (_dir, e) = engine("turn-line-rounds", "");
        let (t, s) = task(&e);
        let prompt = |by: &str, text: &str| {
            e.emit(t, s, "prompt", json!({"by": by, "text": text}));
        };
        let why = ("it ended with 1", false);
        let fix = |round| check_fix::fix_prompt("make test", why, "", round, 2);
        let used = || e.fix_rounds_used(t, check_fix::Which::Full);
        let quick = || e.fix_rounds_used(t, check_fix::Which::Quick);
        prompt("person", "do this");
        // It waited in line, and was taken out of it: only this is left of it.
        e.emit(
            t,
            0,
            "note",
            json!({"text": "Workroom sends it", "check_fix": 1, "of": 2}),
        );
        assert_eq!(used(), 0);
        prompt("workroom", &fix(1));
        prompt("workroom", "Combine these files.");
        assert_eq!(used(), 1);
        // Started again after a lost sign-in: the same round.
        prompt("workroom", &fix(1));
        prompt("workroom", &fix(2));
        assert_eq!(used(), 2);
        prompt("person", "go on");
        assert_eq!(used(), 0);
        // What a quick check found and a check of all the work are counted each alone.
        prompt(
            "workroom",
            &check_fix::quick_prompt("sh words.sh", "it ended with 1", "", 1, 2),
        );
        assert_eq!((quick(), used()), (1, 0));
        for round in [1, 2] {
            prompt(
                "workroom",
                &check_fix::fix_prompt("make test", ("it ended with 1", true), "", round, 2),
            );
        }
        assert_eq!((quick(), used()), (1, 2));
    }

    #[test]
    fn a_message_taken_out_of_the_line_is_kept_and_does_not_go_by_itself() {
        let (_dir, e) = engine("turn-line-out", "[machine]\nturns = \"1\"\n");
        let a = task(&e);
        let message = composer::Extra {
            message: true,
            ..Default::default()
        };
        line_up(&e, a, "do this", "person", message);
        let from_line = composer::Extra {
            from_line: true,
            ..Default::default()
        };
        assert_eq!(e.stop(a.0).unwrap()["stopped"], json!(["turn_line"]));
        assert_eq!(e.stop(a.0).unwrap_err().status, 409);
        // A start that was on its way from the line gets no place any more.
        assert!(e.place(a.0, "claude", true, &from_line).is_err());
        assert_eq!(e.queued(a.0).unwrap()[0]["held"], 1);
        e.send_queued(a.0);
        assert_eq!(e.queued(a.0).unwrap().len(), 1);
    }

    /// A message that reopened a finished task, whose agent is to be told how its branch stands now: taken out of the line
    /// and sent later, the agent is told that still.
    #[test]
    fn a_message_taken_out_of_the_line_keeps_what_its_agent_is_told_first() {
        let (_dir, e) = engine("turn-line-out-told", "[machine]\nturns = \"1\"\n");
        let (task_id, sid) = task(&e);
        let extra = composer::Extra {
            message: true,
            ..Default::default()
        };
        // As `take_message` starts it after `reopen`, with no room: `wait_in_line` gives the words apart.
        e.line_up(&Waiting {
            sid,
            task_id,
            prompt: "one more thing",
            by: "person",
            preface: "Your earlier work in this task was merged into main.",
            extra: &extra,
            account: "claude",
            access: Access::Writes,
        })
        .unwrap();
        assert!(e.out_of_line(task_id).unwrap());
        let row = e
            .db(|c| {
                db::one(
                    c,
                    "SELECT * FROM queued WHERE task_id = ?1",
                    params![task_id],
                )
            })
            .unwrap()
            .unwrap();
        assert_eq!(
            composer::Extra::whole_in(&row).preface,
            "Your earlier work in this task was merged into main."
        );
    }

    #[test]
    fn a_place_kept_for_a_message_that_does_not_go_by_itself_is_given_back() {
        let (_dir, e) = engine("turn-line-kept-message", "[machine]\nturns = \"1\"\n");
        let (a, b) = (task(&e), task(&e));
        let message = || composer::Extra {
            message: true,
            ..Default::default()
        };
        // Taken out of the line, so its message is kept and held; then another is written, and taken back.
        line_up(&e, a, "the first", "person", message());
        assert!(e.out_of_line(a.0).unwrap());
        line_up(&e, a, "the second", "person", message());
        line_up(&e, b, "b", "workflow:o/w", composer::Extra::default());
        let second = e.queued(a.0).unwrap()[1]["id"].as_i64().unwrap();
        e.queued_drop(a.0, second).unwrap();
        assert_eq!(order(&e), [b.0], "nothing of it goes by itself");
        assert_eq!(e.queued(a.0).unwrap()[0]["text"], "the first");
        assert_eq!(e.line_as_shown()[&b.0]["for"], "", "the next one starts");
    }

    /// Two messages wait with the task's place in the line, and the person puts the second in front: it goes first.
    #[test]
    fn a_message_moved_to_the_front_goes_first_when_the_place_in_the_line_comes() {
        let (_dir, e) = engine("turn-line-moved-message", "[machine]\nturns = \"1\"\n");
        let a = task(&e);
        for text in ["first do this", "then that"] {
            let extra = composer::Extra {
                message: true,
                ..Default::default()
            };
            line_up(&e, a, text, "person", extra);
        }
        let second = e.queued(a.0).unwrap()[1]["id"].as_i64().unwrap();
        e.queued_move(a.0, second, &json!({"to": 0})).unwrap();
        assert_eq!(
            e.queued(a.0).unwrap()[0]["text"],
            "then that",
            "as it is shown"
        );
        let its = e.line_entry(a.0).unwrap().row["queued"].as_i64().unwrap();
        let goes = e.next_message(a.0, its, false).unwrap().unwrap();
        assert_eq!(goes["text"], "then that", "as it goes");
        // Back behind the other, and a move of one that leaves the first where it is.
        e.queued_move(a.0, second, &json!({"to": 1})).unwrap();
        let first = e.queued(a.0).unwrap()[0]["id"].as_i64().unwrap();
        let its = || e.line_entry(a.0).unwrap().row["queued"].as_i64().unwrap();
        assert_eq!(its(), first);
        line_up(
            &e,
            a,
            "and this",
            "person",
            composer::Extra {
                message: true,
                ..Default::default()
            },
        );
        e.queued_move(a.0, second, &json!({"to": 2})).unwrap();
        assert_eq!(its(), first);
    }

    /// A task in the line with three messages: one that a failed turn holds back, then M, which has the place, and N.
    fn one_held_back(name: &str) -> (testdir::TestDir, Arc<Engine>, (i64, i64), [i64; 3]) {
        let (dir, e) = engine(name, "[machine]\nturns = \"1\"\n");
        let a = task(&e);
        e.db(|c| {
            db::insert(
                c,
                "INSERT INTO turns (session_id, prompt, state, started_ts, ended_ts) VALUES (?1, 'p', 'failed', 1, ?2)",
                params![a.1, now() - 1],
            )
        })
        .unwrap();
        let k = e
            .db(|c| composer::queue_message(c, a.0, "held back", "", false))
            .unwrap();
        e.db(|c| db::exec(c, "UPDATE queued SET created_ts = created_ts - 5", []))
            .unwrap();
        for text in ["M", "N"] {
            let extra = composer::Extra {
                message: true,
                ..Default::default()
            };
            line_up(&e, a, text, "person", extra);
        }
        let q = e.queued(a.0).unwrap();
        let id = |i: usize| q[i]["id"].as_i64().unwrap();
        assert_eq!(id(0), k);
        let ids = [k, id(1), id(2)];
        (dir, e, a, ids)
    }

    /// The message that goes when the place comes.
    fn goes(e: &Engine, a: (i64, i64)) -> String {
        let its = e.line_entry(a.0).unwrap().row["queued"].as_i64().unwrap();
        let goes = e.next_message(a.0, its, false).unwrap().unwrap();
        goes["text"].as_str().unwrap().to_string()
    }

    #[test]
    fn a_message_moved_up_behind_one_that_is_held_back_goes_first() {
        let (_d, e, a, [_, _, n]) = one_held_back("turn-line-moved-up");
        assert_eq!(goes(&e, a), "M");
        e.queued_move(a.0, n, &json!({"to": 1})).unwrap();
        assert_eq!(goes(&e, a), "N", "the page shows N before M");
    }

    #[test]
    fn a_message_moved_down_sends_none_that_is_held_back() {
        let (_d, e, a, [_, m, _]) = one_held_back("turn-line-moved-down");
        assert_eq!(goes(&e, a), "M");
        e.queued_move(a.0, m, &json!({"to": 2})).unwrap();
        assert_eq!(goes(&e, a), "N", "the held back one must not go");
        // Nor one that the person took out of the line, moved to the front.
        let taken_out = "UPDATE queued SET held = 1 WHERE id = ?1";
        e.db(|c| db::exec(c, taken_out, params![m])).unwrap();
        e.queued_move(a.0, m, &json!({"to": 0})).unwrap();
        assert_eq!(goes(&e, a), "N");
    }

    /// One held back by a turn that failed does not take the place of one that was taken back.
    #[test]
    fn a_place_is_given_back_where_only_a_message_after_a_failed_turn_is_left() {
        let (_dir, e) = engine("turn-line-failed-message", "[machine]\nturns = \"1\"\n");
        let a = task(&e);
        let ended = |state: &str| {
            e.db(|c| {
                db::insert(
                    c,
                    "INSERT INTO turns (session_id, prompt, state, started_ts, ended_ts) VALUES (?1, 'p', ?2, 1, ?3)",
                    params![a.1, state, now()],
                )
            })
            .unwrap();
        };
        let add = |text: &str| {
            let extra = composer::Extra {
                message: true,
                ..Default::default()
            };
            line_up(&e, a, text, "person", extra);
            let waiting = e.queued(a.0).unwrap();
            waiting.last().unwrap()["id"].as_i64().unwrap()
        };
        ended("failed");
        e.db(|c| composer::queue_message(c, a.0, "held back", "", false))
            .unwrap();
        // Written before the turn failed, also when a second goes by just here.
        e.db(|c| db::exec(c, "UPDATE queued SET created_ts = created_ts - 5", []))
            .unwrap();
        let sent = add("sent now");
        assert!(e.message_goes(a.0).unwrap(), "the one its place is for");
        e.queued_drop(a.0, sent).unwrap();
        assert!(order(&e).is_empty());
        // Its place came in the moment it was taken back: the other one does not go for it.
        e.send_from_line(a.0, sent, "");
        assert_eq!(e.queued(a.0).unwrap()[0]["text"], "held back");
        // Two written after the failure, the first of them taken back: the second goes in its place.
        e.db(|c| db::exec(c, "UPDATE turns SET ended_ts = ended_ts - 9", []))
            .unwrap();
        e.db(|c| db::exec(c, "UPDATE queued SET created_ts = created_ts - 9", []))
            .unwrap();
        let sent = add("written after it");
        e.db(|c| composer::queue_message(c, a.0, "and this", "", false))
            .unwrap();
        e.queued_drop(a.0, sent).unwrap();
        assert_eq!(order(&e), [a.0]);
        let next = e.next_message(a.0, sent, false).unwrap().unwrap();
        assert_eq!(next["text"], "and this");
        e.queued_drop(a.0, next["id"].as_i64().unwrap()).unwrap();
        assert!(order(&e).is_empty());
        // After a turn that went well the one that was held back has the place.
        ended("done");
        let sent = add("sent now too");
        e.queued_drop(a.0, sent).unwrap();
        assert_eq!(order(&e), [a.0]);
    }

    #[test]
    fn a_long_wait_is_said_once_and_not_as_an_error() {
        let (_dir, e) = engine("turn-line-still", "");
        let a = task(&e);
        let notes = || {
            e.db(|c| {
                db::rows(
                    c,
                    "SELECT data FROM events WHERE task_id = ?1 AND kind = 'note' AND data LIKE '%the words%'",
                    params![a.0],
                )
            })
            .unwrap()
        };
        // Taken out of the line in the moment before: nothing is said of a wait that is over.
        e.say_still(a.0, a.1, "the words");
        assert!(notes().is_empty());
        line_up(&e, a, "a", "workflow:o/w", composer::Extra::default());
        e.say_still(a.0, a.1, "the words");
        e.say_still(a.0, a.1, "the words");
        let said = notes();
        assert_eq!(said.len(), 1);
        assert!(!said[0]["data"].as_str().unwrap().contains("error"));
    }

    /// The task's turn, cut by a restart: it is to go on by itself.
    fn cut_by_restart(e: &Engine, cut: (i64, i64)) {
        e.db(|c| {
            db::exec(
                c,
                "INSERT INTO resume_after_limit (session_id, task_id, at, since, prompt, why) VALUES (?1, ?2, 1, 1, 'go on', 'restart')",
                params![cut.1, cut.0],
            )
        })
        .unwrap();
    }

    #[test]
    fn a_cut_turn_whose_account_rests_takes_no_room_until_the_reset() {
        let (_dir, e) = engine("turn-line-cut-rests", "[machine]\nturns = \"1\"\n");
        let (cut, b) = (task(&e), task(&e));
        cut_by_restart(&e, cut);
        let ask = || {
            e.place(b.0, "other", true, &composer::Extra::default())
                .unwrap()
                .is_some()
        };
        assert!(!ask(), "it goes on at once: its place is kept");
        // Asked before the database is held below, which it reads itself.
        let account = e.agent_id(cut.0);
        let rests = |until: i64| {
            e.db(|c| {
                db::exec(
                    c,
                    "INSERT OR REPLACE INTO account_rest (account, until, kind, since) VALUES (?1, ?2, '', 1)",
                    params![account, until],
                )
            })
            .unwrap()
        };
        rests(now() + 86_400);
        assert!(ask(), "it starts no sooner than the reset");
        rests(now() - 1);
        assert!(!ask(), "after it, its place is kept again");
    }

    /// A cut turn whose task's folder git can't read is kept, and each look tries it again: it may be so for days. It starts
    /// no sooner than that is over, so it must not keep the others of the line waiting until then.
    #[test]
    fn a_cut_turn_whose_folder_cannot_be_read_takes_no_room_while_it_waits() {
        let (_dir, e) = engine("turn-line-cut-unread", "[machine]\nturns = \"1\"\n");
        e.accept_consent(&crate::consent::hash(&e.facts())).unwrap();
        let (cut, b) = (task(&e), task(&e));
        e.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET worktree = '/nonexistent/copy' WHERE id = ?1",
                params![cut.0],
            )
        })
        .unwrap();
        cut_by_restart(&e, cut);
        for _ in 0..3 {
            e.resume_tick(now());
        }
        assert!(
            e.waits_for_reset(cut.1),
            "it is kept until git can read the folder"
        );
        assert!(!e.unread_told(cut.0).0.is_empty(), "and the task says so");
        line_up(&e, b, "b", "person", composer::Extra::default());
        let all = waits::HoldsAll::default();
        let said = &e.line_view(&all)[&b.0];
        assert_eq!(said["for"], "", "another task waits for it: {said}");
    }

    /// Workroom asked for something itself (two versions of files to combine) before the cut turn went on: that goes
    /// first, and the cut turn after it. It must not wait for the place of the one that waits for it.
    #[test]
    fn a_cut_turn_keeps_no_place_from_what_goes_before_it_in_its_own_task() {
        let (_dir, e) = engine("turn-line-cut-after-ask", "[machine]\nturns = \"1\"\n");
        let cut = task(&e);
        cut_by_restart(&e, cut);
        let ask = composer::Extra {
            ask: writer::Ask::Combine,
            ..Default::default()
        };
        line_up(&e, cut, "Combine these.", "workroom", ask);
        assert!(e.waits_for_reset(cut.1) && e.asks_now(cut.0));
        let all = waits::HoldsAll::default();
        let said = &e.line_view(&all)[&cut.0];
        assert_eq!(said["for"], "", "it waits for its own task's place: {said}");
    }

    /// The look reads the line first, and then what holds each turn: a pause that ends in between is over for a turn whose
    /// row was read before it, and that row does not say yet that the agent is to be taken as its file is now.
    #[test]
    fn a_turn_whose_agent_starts_again_during_a_look_does_not_begin_as_it_stood_before() {
        let (_dir, e) = engine("line-during-look", "");
        e.accept_consent(&crate::consent::hash(&e.facts())).unwrap();
        let sql = |all: &str| {
            e.db(|c| c.execute_batch(all).map_err(|e| e.to_string()))
                .unwrap()
        };
        for _ in 0..12 {
            line_up(&e, task(&e), "p", "person", composer::Extra::default());
        }
        sql("UPDATE tasks SET named_agent = 'nia'");
        for round in 0..20 {
            sql("UPDATE turn_line SET anew = 0, now = 1;
                 INSERT INTO agent_pauses (org, agent, life, name, since, person_id) VALUES ('default', 'nia', 0, 'Nia', 1, '')");
            lock(&e.room).starting.clear();
            let go = std::thread::scope(|s| {
                let looks = s.spawn(|| {
                    let since = Instant::now();
                    loop {
                        let (go, _) = e.line_next();
                        if !go.is_empty() || since.elapsed() > Duration::from_secs(20) {
                            return go;
                        }
                    }
                });
                std::thread::sleep(Duration::from_millis(5 + round));
                sql("BEGIN IMMEDIATE; DELETE FROM agent_pauses; UPDATE turn_line SET anew = 1; COMMIT");
                looks.join().unwrap()
            });
            assert!(!go.is_empty(), "round {round}: none starts");
            assert!(go.iter().all(|e| e.row["anew"] == 1), "round {round}");
        }
    }

    /// A step's start that waits behind Workroom's request to combine takes its agent as its file is now, as one that comes
    /// up does: the pause that held both may have been the time in which the file was changed.
    #[test]
    fn a_start_in_place_of_a_request_takes_its_agent_anew() {
        let (_dir, e) = engine("line-instead-anew", "");
        e.accept_consent(&crate::consent::hash(&e.facts())).unwrap();
        let t = task(&e);
        line_up(&e, t, "step", "workflow", composer::Extra::default());
        let ask = composer::Extra {
            ask: writer::Ask::Combine,
            ..composer::Extra::default()
        };
        line_up(&e, t, "combine", "workroom", ask);
        let sql = |all: &str| {
            e.db(|c| c.execute_batch(all).map_err(|e| e.to_string()))
                .unwrap()
        };
        sql("UPDATE tasks SET named_agent = 'nia';
             INSERT INTO agent_pauses (org, agent, life, name, since, person_id) VALUES ('default', 'nia', 0, 'Nia', 1, '')");
        assert!(e.line_next().0.is_empty(), "held by the pause");
        sql("BEGIN IMMEDIATE; DELETE FROM agent_pauses; UPDATE turn_line SET anew = 1; COMMIT");
        let (go, _) = e.line_next();
        assert!(go.len() == 1 && go[0].behind && go[0].text("prompt") == "step");
        assert_eq!(go[0].row["anew"], 1);
    }

    /// A look between the two passes the task by, as it stands in the line still: its messages are for the next look.
    #[test]
    fn a_place_left_for_before_you_start_has_the_clock_look_once_more() {
        let (_dir, e) = engine("line-left-unaccepted", "");
        let t = task(&e);
        line_up(&e, t, "p", "workroom", composer::Extra::default());
        let why = e.require_consent().unwrap_err();
        e.accept_consent(&crate::consent::hash(&e.facts())).unwrap();
        assert!(e.consent_again());
        e.line_start_refused(t.0, &e.line_entry(t.0).unwrap(), &why);
        assert!(!e.in_line(t.0) && e.consent_again());
    }

    // ------------------------------------------------------------------ work that is under way before new work

    /// The order of a line: `n` a new task's turn, `u` one under way, `f` one put at the front, each with its `since`.
    fn ordered(line: &[(char, i64)]) -> Vec<usize> {
        let stands = |&(what, since): &(char, i64)| Stands {
            front: what == 'f',
            under_way: what == 'u',
            since,
        };
        in_order(&line.iter().map(stands).collect::<Vec<_>>())
    }

    #[test]
    fn work_under_way_goes_before_new_work_that_came_less_than_two_hours_before_it() {
        const H: i64 = 60 * 60;
        // Only new tasks, or only work under way: as they came, whatever their times say.
        assert_eq!(ordered(&[('n', 5), ('n', 1), ('n', 9 * H)]), [0, 1, 2]);
        assert_eq!(ordered(&[('u', 9 * H), ('u', 1), ('u', 5)]), [0, 1, 2]);
        assert!(ordered(&[]).is_empty());
        assert_eq!(
            ordered(&[('n', 0), ('n', 1), ('u', 2), ('u', 3)]),
            [2, 3, 0, 1]
        );
        // Two hours exactly is enough, and a second less is not.
        for (came, first) in [(2 * H - 1, 1), (2 * H, 0), (2 * H + 1, 0)] {
            assert_eq!(ordered(&[('n', 0), ('u', came)])[0], first, "{came}");
        }
        // What was put at the front stays there, in its own order.
        assert_eq!(
            ordered(&[('f', 9 * H), ('f', 0), ('n', 0), ('u', 1)]),
            [0, 1, 3, 2]
        );
        // New tasks held for three hours go before a mend that comes then, and newer ones after it.
        assert_eq!(
            ordered(&[('n', 0), ('n', 1), ('n', 2 * H), ('u', 3 * H)]),
            [0, 1, 3, 2]
        );
        // The times need not grow along the line: each group keeps its order, and each turn is there once.
        assert_eq!(
            ordered(&[('n', 9 * H), ('u', 8 * H), ('n', 0), ('u', 1), ('n', 5)]),
            [1, 3, 0, 2, 4]
        );
    }

    fn sql_on(e: &Engine, (task_id, _): (i64, i64), text: &str) {
        e.db(|c| db::exec(c, text, params![task_id])).unwrap();
    }

    const DONE: &str = "INSERT INTO turns (session_id, prompt, state, started_ts) \
                        SELECT id, 'p', 'done', 1 FROM sessions WHERE task_id = ?1";

    /// Each of the four signs, and what is none.
    #[test]
    fn a_task_is_under_way_by_its_own_turns_steps_and_work() {
        let (_dir, e) = engine("line-under-way", "[machine]\nturns = \"1\"\n");
        let turn = |set: &str| {
            format!(
                "INSERT INTO turns (session_id, prompt, started_ts, state, read_only, commit_sha) \
                 SELECT id, 'p', 1, {set} FROM sessions WHERE task_id = ?1"
            )
        };
        let begun = "INSERT INTO begun_from (task_id, from_task, message, turn_id, before, commit_sha) VALUES (?1, 1, 1, 1, 0, 'c0')";
        let visits = |v: &str| format!("UPDATE tasks SET visits = '{v}' WHERE id = ?1");
        let signs = [
            (turn("'done', 1, ''"), false),
            (turn("'failed', 0, ''"), false),
            (begun.to_string(), false),
            (visits(""), false),
            (visits("{\"plan\":1,\"build\":1}"), false),
            (visits("{\"plan\":1,\"build\":2}"), true),
            (turn("'interrupted', 0, 'c1'"), true),
            (turn("'done', 0, ''"), true),
            (
                "UPDATE sessions SET work_pending = 'x' WHERE task_id = ?1".to_string(),
                true,
            ),
        ];
        for (sign, under_way) in signs {
            let t = task(&e);
            sql_on(&e, t, &sign);
            line_up(&e, t, "p", "workflow:o/w", composer::Extra::default());
            let entry = e.line_entry(t.0).unwrap();
            assert_eq!(entry.stands.under_way, under_way, "{sign}");
            assert!(entry.row.get("under_way").is_none());
            e.leave_line(t.0);
        }
    }

    /// The line of an older version, or one whose first have gone, begins at any number.
    #[test]
    fn what_is_put_at_the_front_stays_there_in_a_line_that_begins_later() {
        let (_dir, e) = engine("line-front-57", "[machine]\nturns = \"1\"\n");
        let plain = composer::Extra::default;
        let (new, other, first, cut) = (task(&e), task(&e), task(&e), task(&e));
        for t in [new, other, first] {
            line_up(&e, t, "p", "workflow:o/w", plain());
        }
        sql_on(
            &e,
            other,
            "UPDATE turn_line SET pos = pos + 56 WHERE ?1 > 0",
        );
        sql_on(&e, other, DONE);
        assert_eq!(order(&e), [other.0, new.0, first.0]);
        e.line_first(first.0).unwrap();
        assert_eq!(order(&e), [first.0, other.0, new.0]);
        let restarted = composer::Extra {
            after_restart: Some(rest::AfterLimit { chain: 3, hop: 1 }),
            front: true,
            ..plain()
        };
        line_up(&e, cut, "go on", "person", restarted);
        assert_eq!(order(&e), [cut.0, first.0, other.0, new.0]);
        // Where only such turns are left, the next to come is not one of them.
        e.leave_line(other.0);
        e.leave_line(new.0);
        line_up(&e, new, "p", "workflow:o/w", plain());
        let stands = |t: (i64, i64)| e.line_entry(t.0).unwrap().stands.front;
        assert!(!stands(new) && stands(cut) && stands(first));
    }

    #[test]
    fn a_coming_mend_gets_the_free_place_that_new_tasks_wait_for_and_a_new_task_does_not() {
        let (_dir, e) = engine("line-coming", "[machine]\nturns = \"1\"\n");
        e.accept_consent(&crate::consent::hash(&e.facts())).unwrap();
        let plain = composer::Extra::default;
        let (waits, new, mend) = (task(&e), task(&e), task(&e));
        sql_on(&e, mend, DONE);
        line_up(&e, waits, "p", "workflow:o/w", plain());
        assert!(e.place(new.0, "claude", true, &plain()).unwrap().is_none());
        drop(
            e.place(mend.0, "claude", true, &plain())
                .unwrap()
                .expect("the mend has the place"),
        );
        // One that has waited for two hours goes before it.
        sql_on(
            &e,
            waits,
            "UPDATE turn_line SET since = since - 7200 WHERE task_id = ?1",
        );
        assert!(e.place(mend.0, "claude", true, &plain()).unwrap().is_none());
        // In the line, the mend starts from it: its row is as the look read it.
        sql_on(
            &e,
            waits,
            "UPDATE turn_line SET since = since + 7200 WHERE task_id = ?1",
        );
        line_up(&e, mend, "mend", "workflow:o/w", plain());
        let (go, _) = e.line_next();
        assert_eq!(go.iter().map(|e| e.task_id).collect::<Vec<_>>(), [mend.0]);
    }

    #[test]
    fn a_start_in_place_of_a_request_stands_where_the_request_stood() {
        let (_dir, e) = engine("line-instead-group", "[machine]\nturns = \"1\"\n");
        e.accept_consent(&crate::consent::hash(&e.facts())).unwrap();
        let plain = composer::Extra::default;
        let (new, mend) = (task(&e), task(&e));
        sql_on(&e, mend, DONE);
        line_up(&e, new, "p", "workflow:o/w", plain());
        line_up(&e, mend, "step", "workflow:o/w", plain());
        let ask = composer::Extra {
            ask: writer::Ask::Combine,
            ..plain()
        };
        line_up(&e, mend, "combine", "workroom", ask);
        let why = e.line_as_shown()[&new.0]["why"].clone();
        assert!(why.as_str().unwrap().ends_with("goes first"), "{why}");
        let (go, _) = e.line_next();
        assert!(go.len() == 1 && go[0].behind && go[0].text("prompt") == "step");
        assert!(go[0].stands.under_way);
    }

    /// Said only where the one that came later is the reason: not of one put first, held, or waiting for another limit.
    #[test]
    fn a_new_task_that_was_passed_says_why_and_no_other() {
        let limits = "turns_at_once = \"one=1\"\n[machine]\nturns = \"1\"\n";
        let (_dir, e) = engine("line-passed", limits);
        let plain = composer::Extra::default;
        let (new, mend) = (task(&e), task(&e));
        sql_on(&e, mend, DONE);
        line_up(&e, new, "p", "workflow:o/w", plain());
        line_up(&e, mend, "mend", "workflow:o/w", plain());
        let on = |t, account: &str| {
            let set = format!("UPDATE turn_line SET account = '{account}' WHERE task_id = ?1");
            sql_on(&e, t, &set);
        };
        let why = |t: (i64, i64)| {
            let said = e.line_as_shown().remove(&t.0).unwrap();
            said["why"].as_str().unwrap().to_string()
        };
        let machine = "this machine runs 1 turn at once";
        let passed = format!("{machine}; work that is under way goes first");
        assert_eq!((why(new), order(&e)), (passed.clone(), vec![mend.0, new.0]));
        assert!(!why(mend).contains("goes first"));
        // It waits for an account of its own, and the new task's turn on another goes past it.
        let running = task(&e).0;
        lock(&e.room).taking.insert(running, reads("one"));
        on(mend, "one");
        assert!(why(mend).contains("takes 1 turn at once"), "{}", why(mend));
        assert_eq!(why(new), "there is room, and it is starting");
        lock(&e.room)
            .taking
            .insert(running, super::tests::on("one"));
        assert_eq!(
            why(new),
            machine,
            "it waits for the machine, the mend does not"
        );
        // Both wait for the machine, the mend put first by the person.
        on(mend, "claude");
        assert_eq!(why(new), passed);
        e.line_first(mend.0).unwrap();
        assert_eq!(why(new), machine);
        // One that is held.
        sql_on(&e, mend, "UPDATE turn_line SET pos = 9 WHERE task_id = ?1");
        let project = "UPDATE projects SET paused_ts = 1 WHERE id = (SELECT project_id FROM tasks WHERE id = ?1)";
        sql_on(&e, mend, project);
        assert_eq!((why(new), order(&e)[0]), (machine.to_string(), mend.0));
    }

    fn taken_message(e: &Engine, to: i64) -> Value {
        let m = json!({"from_task": 1, "from_turn": 1, "from_actor": "agent:qa", "from_name": "QA", "to_task": to,
            "text": "Done?", "needs_reply": 1, "reply_to": 0, "chain": 0, "hop": 0, "state": "waiting", "why": ""});
        let id = e.db(|c| messages::write_message(c, &m)).unwrap().0;
        e.db(|c| {
            db::exec(
                c,
                "UPDATE messages SET state = 'delivered', delivered_ts = 5 WHERE id = ?1",
                params![id],
            )
        })
        .unwrap();
        e.row("messages", id).unwrap()
    }

    fn message_state(e: &Engine, m: &Value) -> (String, i64) {
        let r = e.row("messages", m["id"].as_i64().unwrap()).unwrap();
        (
            r["state"].as_str().unwrap().to_string(),
            r["delivered_turn"].as_i64().unwrap(),
        )
    }

    #[test]
    fn a_wake_in_line_puts_its_message_back_and_sets_the_flag() {
        let (_dir, e) = engine("turn-line-wake-back", "[machine]\nturns = \"1\"\n");
        let (a, b) = (task(&e), task(&e));
        // A new row in the line puts its message back in the same transaction and sets the flag.
        let m1 = taken_message(&e, a.0);
        let extra = composer::Extra {
            woken: vec![m1.clone()],
            ..Default::default()
        };
        let back = extra.woken_back.clone();
        line_up(&e, a, "answer", "workroom", extra);
        assert_eq!(e.line_entry(a.0).unwrap().text("how"), "wake");
        assert_eq!(message_state(&e, &m1), ("waiting".into(), 0));
        assert!(back.load(Ordering::SeqCst));

        // A wake for a task that already has a place (`keeps`) keeps the row, puts its message back, and gives it once.
        line_up(&e, b, "step", "workflow:o/w", composer::Extra::default());
        let m2 = taken_message(&e, b.0);
        let extra = composer::Extra {
            woken: vec![m2.clone()],
            ..Default::default()
        };
        let back = extra.woken_back.clone();
        line_up(&e, b, "answer", "workroom", extra);
        assert_eq!(e.line_entry(b.0).unwrap().text("how"), "turn");
        assert_eq!(message_state(&e, &m2), ("waiting".into(), 0));
        assert!(back.load(Ordering::SeqCst));
        let mut turn_extra = composer::Extra::default();
        let turn_id = e
            .db(|c| {
                db::insert(
                    c,
                    "INSERT INTO turns (session_id, prompt, state, started_ts) VALUES (?1, 'step', 'running', 1)",
                    params![b.1],
                )
            })
            .unwrap();
        let handed = e.messages_for_turn(b.0, turn_id, &mut turn_extra);
        assert_eq!(handed.len(), 1);
        assert_eq!(handed[0].0["id"], m2["id"]);
        assert_eq!(message_state(&e, &m2), ("delivered".into(), turn_id));
        assert!(e.waiting_for(b.0).is_empty());
    }

    #[test]
    fn early_returns_restart_and_failed_write_leave_the_flag_false() {
        let (_dir, e) = engine("turn-line-wake-stays-out", "[machine]\nturns = \"1\"\n");
        let (a, b, f) = (task(&e), task(&e), task(&e));
        line_up(&e, a, "answer", "workroom", composer::Extra::default());
        sql_on(
            &e,
            a,
            "UPDATE turn_line SET how = 'wake' WHERE task_id = ?1",
        );

        // `from_line` leaves the message delivered and the flag false; wake puts it back.
        let m_from = taken_message(&e, a.0);
        let extra = composer::Extra {
            from_line: true,
            woken: vec![m_from.clone()],
            ..Default::default()
        };
        let back = extra.woken_back.clone();
        line_up(&e, a, "answer", "workroom", extra);
        assert_eq!(e.line_entry(a.0).unwrap().text("how"), "wake");
        assert!(!back.load(Ordering::SeqCst));
        assert_eq!(message_state(&e, &m_from), ("delivered".into(), 0));
        e.save_untaken_unless_back(&[&m_from], &back);
        assert_eq!(message_state(&e, &m_from), ("waiting".into(), 0));

        // `over_ask` leaves the message delivered and the flag false; wake puts it back.
        let m_over = taken_message(&e, a.0);
        let extra = composer::Extra {
            over_ask: true,
            woken: vec![m_over.clone()],
            ..Default::default()
        };
        let back = extra.woken_back.clone();
        line_up(&e, a, "answer", "workroom", extra);
        assert!(!back.load(Ordering::SeqCst));
        assert_eq!(message_state(&e, &m_over), ("delivered".into(), 0));
        e.save_untaken_unless_back(&[&m_over], &back);
        assert_eq!(message_state(&e, &m_over), ("waiting".into(), 0));

        // Restart refuses a wake not from the line, and holds one that is; both leave the flag false.
        let m_refused = taken_message(&e, b.0);
        let row_b = e.row("tasks", b.0).unwrap();
        let extra = composer::Extra {
            woken: vec![m_refused.clone()],
            ..Default::default()
        };
        assert!(e
            .hold_turn(b.1, &row_b, "answer", "workroom", &extra)
            .is_err());
        assert!(!extra.woken_back.load(Ordering::SeqCst));
        assert_eq!(message_state(&e, &m_refused), ("delivered".into(), 0));
        e.save_untaken_unless_back(&[&m_refused], &extra.woken_back);
        assert_eq!(message_state(&e, &m_refused), ("waiting".into(), 0));

        let m_held = taken_message(&e, a.0);
        let row_a = e.row("tasks", a.0).unwrap();
        let extra = composer::Extra {
            from_line: true,
            woken: vec![m_held.clone()],
            ..Default::default()
        };
        assert_eq!(
            e.hold_turn(a.1, &row_a, "answer", "workroom", &extra)
                .unwrap(),
            restart::HELD
        );
        assert!(!extra.woken_back.load(Ordering::SeqCst));
        assert_eq!(message_state(&e, &m_held), ("delivered".into(), 0));
        e.save_untaken_unless_back(&[&m_held], &extra.woken_back);
        assert_eq!(message_state(&e, &m_held), ("waiting".into(), 0));

        // A failed write in `line_up` writes no row and leaves the flag false; wake puts the message back.
        let m_fail = taken_message(&e, f.0);
        let trig = format!(
            "CREATE TRIGGER fail_line BEFORE INSERT ON turn_line WHEN NEW.task_id = {} BEGIN SELECT RAISE(ABORT, 'disk full'); END",
            f.0
        );
        e.db(|c| db::exec(c, &trig, [])).unwrap();
        let extra = composer::Extra {
            woken: vec![m_fail.clone()],
            ..Default::default()
        };
        let res = e.line_up(&Waiting {
            sid: f.1,
            task_id: f.0,
            prompt: "answer",
            by: "workroom",
            preface: "",
            extra: &extra,
            account: &e.agent_id(f.0),
            access: Access::Writes,
        });
        assert!(res.is_err());
        assert!(e.line_entry(f.0).is_none());
        assert!(!extra.woken_back.load(Ordering::SeqCst));
        assert_eq!(message_state(&e, &m_fail), ("delivered".into(), 0));
        e.save_untaken_unless_back(&[&m_fail], &extra.woken_back);
        assert_eq!(message_state(&e, &m_fail), ("waiting".into(), 0));
    }
}
