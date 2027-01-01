//! A workflow's command waits for its place on this machine (`check_line.rs`), before a restart of Workroom and after one.
//!
//! - **The wait is a line in the item's row** (`running.waits`), as the wait for the project's check is
//!   (`project_check.rs`): it does not hold the item. What a person does first (a stop, a move, an outcome, a message)
//!   takes the row over, and the command does not run.
//! - **What the list carries is kept beside it** ([`Chain::kept`]), under a number of the wait's own (`running.n`), so the
//!   list goes on at this very command, also in the Workroom that starts after this one.
//! - **It starts in one place** ([`Engine::command_begins`]): whoever gets the place takes the item, reads the row again,
//!   takes the word `waits` away and only then starts the command. Where that cannot be written, it does not start.
//! - **A mark without the word is a command that may have run.** After a restart it is run again only where its step says
//!   that this is safe (`run_again_after_restart`): it then waits for its place as any other ([`Engine::command_cut`]).

use super::*;
use crate::engine::check_line::Place;
use crate::engine::cuts::MOST_CUTS_IN_A_ROW;
use crate::engine::words_kept::{said_waits, SAID};
use crate::workflows::RUN_AGAIN;

/// The kind under which what a command's list carries is kept (`workflow_kept`).
const KEPT: &str = "command_wait";
/// How long a command that has its place tries to get the item, and how long it waits to ask for a place again.
const TRIES: Duration = Duration::from_secs(2);
const LATER: Duration = Duration::from_millis(500);
const CUTS: &str = "cuts";

/// A message of the person's as it is kept, and as it was: `None` where there is none.
fn comment_kept((text, extra): &Comment) -> Value {
    json!({"text": text, "extra": extra.stored_whole().to_string()})
}

pub(in crate::engine) fn comment_of(kept: &Value) -> Option<Comment> {
    let text = kept["text"].as_str()?.to_string();
    Some((text, composer::Extra::whole_in(kept)))
}

/// The mark of the command that waits in the item's row, and the message its list had still to tell an agent.
fn wait_in(c: &Connection, task_id: i64) -> Result<Option<(Value, Option<Comment>)>, String> {
    let task = db::one(c, "SELECT flow FROM tasks WHERE id = ?1", params![task_id])?;
    let Some(flow) = task.map(|t| Flow::of(&t)).filter(Flow::waits_for_command) else {
        return Ok(None);
    };
    let wait = flow.0["running"].clone();
    let said = list_said(c, task_id, &wait)?;
    Ok(Some((wait, said)))
}

/// The message that the list of the command whose mark is `mark`, waiting or at work, had still to tell an agent.
fn list_said(c: &Connection, task_id: i64, mark: &Value) -> Result<Option<Comment>, String> {
    let kept = db::one(
        c,
        "SELECT data FROM workflow_kept WHERE task_id = ?1 AND kind = ?2",
        params![task_id, KEPT],
    )?;
    Ok(kept
        .and_then(|k| serde_json::from_str::<Value>(k["data"].as_str()?).ok())
        .filter(|k| k["n"] == mark["n"])
        .and_then(|k| Chain::of_kept(&k["chain"])?.comment))
}

/// Take what a stopped wait left to tell: the turn that is being written tells it (`begin_in_db`).
pub(in crate::engine) fn take_said_before(
    c: &Connection,
    task_id: i64,
) -> Result<Option<Comment>, String> {
    let row = db::one(
        c,
        "DELETE FROM workflow_kept WHERE task_id = ?1 AND kind = ?2 RETURNING data",
        params![task_id, SAID],
    )?;
    Ok(row.and_then(|k| comment_of(&serde_json::from_str(k["data"].as_str()?).ok()?)))
}

/// Keep what the person said for the agent that starts next, in the order they said it: what was kept before, then the
/// words of an outcome or a move, which no longer stand as `choice`, then the message `said`. What is kept is so always
/// older than the choice, and the choice older than a message still under way, but for one with `Extra::ahead`.
pub(in crate::engine) fn keep_said(
    c: &Connection,
    task_id: i64,
    said: Option<Comment>,
) -> Result<(), String> {
    let row = db::one(
        c,
        "DELETE FROM workflow_kept WHERE task_id = ?1 AND kind = 'choice' RETURNING data",
        params![task_id],
    )?;
    let chose = row
        .and_then(|k| serde_json::from_str(k["data"].as_str()?).ok())
        .and_then(|choice| outcomes::choice_told(&choice));
    keep_behind(c, task_id, in_order(chose, said))
}

/// The words of an outcome or a move and the message that goes with it, in the order they were said.
pub(in crate::engine) fn in_order(chose: Option<String>, said: Option<Comment>) -> Option<Comment> {
    match (chose, said) {
        (Some(chose), Some((text, extra))) if extra.ahead.is_some() => {
            Some((format!("{text}\n\n{chose}"), extra))
        }
        (Some(chose), Some((text, extra))) => {
            Some((format!("{chose}\n\nThe person wrote:\n\n{text}"), extra))
        }
        (Some(chose), None) => Some((chose, composer::Extra::default())),
        (None, said) => said,
    }
}

/// What the next agent is told before words that a cut turn had read.
pub(in crate::engine) const READ: &str = "An agent before you may have read what the person wrote here, and its turn was cut. Look at what is there \
                    first: some of it may be done.";

/// A turn that is kept as `row` is dropped: what the person said that it carried is with the item again, before all that
/// they said since. Where its agent had begun, the next one is told that, once. What they said while it ran
/// (`Extra::heard`) goes back of a step's turn alone: their own is dropped only where nobody is to be told.
pub(in crate::engine) fn said_goes_back(
    c: &Connection,
    id: i64,
    row: &Value,
) -> Result<(), String> {
    let kept = composer::Extra::stored_in(row);
    let heard = kept.heard.iter().filter(|_| turn_behind::by_step(row));
    let read = !kept.whole || !kept.heard.is_empty();
    let all = kept.said.flatten().map(|said| *said).into_iter();
    let all = all.chain(heard.filter_map(comment_of));
    let Some(mut said) = all.reduce(said_since) else {
        return Ok(());
    };
    let told = &mut said.1.preface;
    if turn_behind::goes_on(row) && read && !told.contains(READ) {
        *told = format!("{READ}\n\n{told}").trim_end().to_string();
    }
    let since = take_said_before(c, id)?.into_iter();
    flow_keep_in(c, id, SAID, &comment_kept(&since.fold(said, said_since)))
}

/// Keep that behind what was kept before; the words of an outcome or a move stay as they are.
fn keep_behind(c: &Connection, task_id: i64, since: Option<Comment>) -> Result<(), String> {
    let before = take_said_before(c, task_id)?;
    match before.into_iter().chain(since).reduce(said_since) {
        Some(all) => flow_keep_in(c, task_id, SAID, &comment_kept(&all)),
        None => Ok(()),
    }
}

/// Whether there are words of an outcome or a move that no agent was told.
fn choice_waits(c: &Connection, task_id: i64) -> Result<bool, String> {
    let row = db::one(
        c,
        "SELECT 1 FROM workflow_kept WHERE task_id = ?1 AND kind = 'choice' AND json_extract(data, '$.message') IS NOT NULL",
        params![task_id],
    )?;
    Ok(row.is_some())
}

/// Whether something is kept for the item. The conversation says so now, and need not do so again ([`UNSAID`]).
fn said_is_told_of(c: &Connection, task_id: i64) -> Result<bool, String> {
    let row = db::one(
        c,
        "UPDATE workflow_kept SET data = json_remove(data, '$.' || ?3) WHERE task_id = ?1 AND kind = ?2 RETURNING 1 AS n",
        params![task_id, SAID, UNSAID],
    )?;
    Ok(row.is_some())
}

impl Flow {
    /// The item's command waits for its place on this machine, and goes on by itself then.
    pub(in crate::engine) fn waits_for_command(&self) -> bool {
        self.0["running"]["action"] == "run_command" && self.0["running"]["waits"] == json!(true)
    }

    /// Whether it is the wait of this number.
    fn is_wait(&self, n: i64) -> bool {
        self.waits_for_command() && self.0["running"]["n"] == json!(n)
    }
}

/// A word of the program's own, as it was before it was kept.
fn one_of(words: &[&'static str], kept: &Value) -> Option<&'static str> {
    words.iter().copied().find(|w| kept == w)
}

impl Chain {
    /// All of it, for a list that goes on later. Every field is named here and in [`Chain::of_kept`], with nothing left
    /// out by `..`: one that is added does not compile until both say what becomes of it.
    pub(super) fn kept(&self) -> Value {
        let Chain {
            cause: Cause { principal, by },
            moves,
            at,
            reported,
            about,
            stale,
            may_ask_again,
            comment,
            came,
            capped,
            command,
            told_check,
            beside,
            no_try,
            over,
        } = self;
        json!({
            "principal": principal,
            "by": by,
            "moves": moves,
            "at": at,
            "reported": reported.as_ref().map(|r| match r {
                Ok(Reported { word, from }) => json!({"word": word, "from": from}),
                Err(why) => json!({ "why": why }),
            }),
            "about": about.as_ref().map(|(head, looked)| json!({"head": head, "looked": looked})),
            "stale": stale,
            "may_ask_again": may_ask_again,
            "comment": comment.as_ref().map(comment_kept),
            "came": came,
            "capped": capped,
            "command": command,
            "told_check": told_check,
            "beside": beside,
            "no_try": no_try,
            "over": over,
        })
    }

    /// What [`Chain::kept`] kept; `None` where it cannot be read.
    pub(super) fn of_kept(v: &Value) -> Option<Chain> {
        let text = |v: &Value| v.as_str().map(str::to_string);
        let there = |k: &str| Some(&v[k]).filter(|x| !x.is_null());
        Some(Chain {
            cause: Cause {
                principal: text(&v["principal"])?,
                by: text(&v["by"])?,
            },
            moves: usize::try_from(v["moves"].as_u64()?).ok()?,
            at: usize::try_from(v["at"].as_u64()?).ok()?,
            reported: match there("reported") {
                None => None,
                Some(r) => Some(match text(&r["why"]) {
                    Some(why) => Err(why),
                    None => Ok(Reported {
                        word: text(&r["word"])?,
                        from: one_of(&["message", "command", "person"], &r["from"])?,
                    }),
                }),
            },
            about: match there("about") {
                None => None,
                Some(a) => Some((
                    text(&a["head"])?,
                    one_of(
                        &[BY_AGENT, BY_COMMAND, BY_CHECK, BY_QUICK_CHECK],
                        &a["looked"],
                    )?,
                )),
            },
            stale: text(&v["stale"]),
            may_ask_again: v["may_ask_again"].as_bool()?,
            comment: match there("comment") {
                None => None,
                Some(c) => Some(comment_of(c)?),
            },
            came: text(&v["came"]),
            capped: text(&v["capped"]),
            command: text(&v["command"]),
            told_check: v["told_check"].as_bool()?,
            beside: v["beside"].clone(),
            no_try: v["no_try"].as_bool()?,
            over: v["over"].as_bool()?,
        })
    }
}

/// A command that has its place and the item, and whose row says that it runs.
struct Begun {
    at: At,
    value: Value,
    chain: Chain,
    head: String,
    /// Who was at hand when the list was set off.
    person: String,
}

/// A wait that a message of the person's took over.
pub(in crate::engine) struct TakenOver {
    /// Its mark, as it was in the item's row.
    wait: Value,
    /// The message its list still had to tell an agent: it goes with the new one, before it.
    pub said: Option<Comment>,
    /// The waiting message that takes over (its id, words and attachments), as it was before it was given those words.
    queued: Option<(i64, Value)>,
}

/// What became of a command that got its place.
enum Taken {
    Begins(Box<Begun>),
    /// Something else is under way on the item, or the row could not be written: asked again in a moment.
    NotNow,
    /// It is not to run any more.
    Over,
    /// It cannot go on by itself, and why.
    No(String),
}

impl Engine {
    /// The command of the list begins its wait: written to the item's row with what the list carries, then a thread of its
    /// own asks for the place. The list ends here.
    pub(super) fn command_waits(
        self: &Arc<Self>,
        at: &At,
        value: &Value,
        chain: &Chain,
        head: &str,
    ) -> Result<(), String> {
        let task_id = at.task_id;
        let n = self.flow_kept(task_id, KEPT)["n"].as_i64().unwrap_or(0) + 1;
        let kept = json!({"n": n, "trigger": at.trigger, "sha": at.sha, "head": head, "person": people::at_hand(),
            "chain": chain.kept()});
        let mark = json!({"action": "run_command", "step": at.step_id(), "run": value["run"], "since": now(),
            "waits": true, "n": n, "again": value[RUN_AGAIN] == json!(true), CUTS: 0});
        self.db(|c| {
            flow_keep_in(c, task_id, KEPT, &kept)?;
            flow_put_in(c, task_id, |f| {
                f["waiting"] = json!("");
                f["why"] = json!("");
                f["running"] = mark;
            })
        })
        .map_err(|e| format!("its wait could not be written down: {}", e.text))?;
        self.flow_state(task_id);
        self.command_asks(task_id);
        Ok(())
    }

    /// Every item whose command waits asks for its place: at a start, when a restart is called off, and when a project
    /// goes on after a pause. With `only`, that one alone, once its cut turn's work is back.
    /// None where they can't be read ([`Engine::look`]).
    pub(super) fn commands_again(self: &Arc<Self>, only: Option<i64>, sure: bool) -> Option<()> {
        let rows = self.waiting(
            sure,
            "the list of commands that wait for their place",
            "SELECT id FROM seen_tasks WHERE CASE WHEN json_valid(flow) THEN json_extract(flow, '$.running.waits') END = 1",
        )?;
        for id in rows.iter().filter_map(|r| r["id"].as_i64()) {
            if only.is_none_or(|t| t == id) {
                self.command_asks(id);
            }
        }
        Some(())
    }

    /// Ask for the place of the item's waiting command, in a thread of its own. One thread asks for one wait.
    fn command_asks(self: &Arc<Self>, task_id: i64) {
        let n = self.row("tasks", task_id).ok().and_then(|t| {
            let flow = Flow::of(&t);
            flow.0["running"]["n"]
                .as_i64()
                .filter(|_| flow.waits_for_command())
        });
        let Some(n) = n.filter(|n| self.command_may_begin(task_id, *n)) else {
            return;
        };
        if lock(&self.command_waiters).insert(task_id, n) == Some(n) {
            return;
        }
        let me = self.clone();
        let asks = std::thread::Builder::new()
            .name(format!("flow-{task_id}"))
            .spawn(move || {
                me.command_waiter(task_id, n);
                {
                    let mut asks = lock(&me.command_waiters);
                    if asks.get(&task_id) == Some(&n) {
                        asks.remove(&task_id);
                    }
                }
                // Its project may have gone on just as this one gave up.
                me.command_asks(task_id);
            });
        if asks.is_err() {
            lock(&self.command_waiters).remove(&task_id);
            self.command_wait_stuck(
                task_id,
                "the thread that waits for the command's place could not be started",
            );
        }
    }

    /// Whether the wait `n` of the item goes on: nobody took the item over, its project is not paused, and its cut work
    /// is back.
    fn command_may_begin(&self, task_id: i64, n: i64) -> bool {
        self.row("tasks", task_id)
            .is_ok_and(|t| Flow::of(&t).is_wait(n) && !TaskState::is_closed(&t))
            && self.task_held(task_id).is_none()
            && !lock(&self.bringing).contains_key(&task_id)
    }

    /// Whether something else comes first on the item: "Before you start", or a turn and what follows it.
    fn command_comes_later(&self, task_id: i64) -> bool {
        self.require_consent().is_err()
            || self.turn_to_follow(task_id)
            || !matches!(self.running_session(task_id), Ok(None))
    }

    fn command_waiter(self: &Arc<Self>, task_id: i64, n: i64) {
        let gone = || !self.command_may_begin(task_id, n);
        while !gone() {
            if !self.command_comes_later(task_id) {
                let place = self.heavy_place(task_id, "The workflow's command", &gone, &|| {});
                let Some(place) = place else { return };
                if self.command_begins(task_id, n, place) {
                    return;
                }
            }
            std::thread::sleep(LATER);
        }
    }

    /// The command of the wait `n` has its place: take the item, look again, and run it and the rest of its list. False
    /// when it is to ask for a place again. The place is given back meanwhile: who holds the item may wait for one.
    fn command_begins(self: &Arc<Self>, task_id: i64, n: i64, place: Place<'_>) -> bool {
        let until = std::time::Instant::now() + TRIES;
        let claim = loop {
            if let Some(claim) = self.flow_try_claim(task_id) {
                break claim;
            }
            if std::time::Instant::now() >= until {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        // There before the row says that it runs: a Stop finds the one or the other.
        let stop = Arc::new(AtomicBool::new(false));
        lock(&self.commands).insert(task_id, stop.clone());
        let taken = self.command_taken(task_id, n);
        let Taken::Begins(begun) = taken else {
            lock(&self.commands).remove(&task_id);
            drop(place);
            let mut stuck = false;
            let over = match taken {
                // Not over a message that took its place just now, without holding the item.
                Taken::No(why) => {
                    stuck = self
                        .row("tasks", task_id)
                        .is_ok_and(|t| Flow::of(&t).is_wait(n));
                    if stuck {
                        self.command_wait_stuck(task_id, &why);
                    }
                    true
                }
                Taken::NotNow if stop.load(Ordering::SeqCst) => {
                    self.command_wait_stopped(task_id);
                    true
                }
                Taken::NotNow => false,
                // Another wait has taken over, and the Stop was told that the item's command is ended.
                Taken::Over if stop.load(Ordering::SeqCst) && self.waits_for_command(task_id) => {
                    self.command_wait_stopped(task_id);
                    true
                }
                _ => true,
            };
            self.flow_done(claim);
            if stuck {
                self.notice_after_wait(
                    task_id,
                    format!("ready-command-{task_id}-{n}"),
                    "Its command could not start.",
                );
            }
            return over;
        };
        let Begun {
            at,
            value,
            mut chain,
            head,
            person,
        } = *begun;
        let principal = chain.cause.principal.clone();
        let after_turn = chain.cause.by == "turn_end";
        let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            people::by(&person, || {
                with_principal(&principal, || {
                    let ran = self.command_runs(&at, &value, &mut chain, &head, &stop, place);
                    lock(&self.commands).remove(&task_id);
                    // It has ended: only its number is of use, for the next wait to have another.
                    self.flow_keep(task_id, KEPT, &json!({ "n": n }));
                    let did = self.command_did(&at, ran, &mut chain);
                    self.flow_chain_run(task_id, &at.trigger, chain, Some(did));
                });
            });
        }));
        if ran.is_err() {
            lock(&self.commands).remove(&task_id);
            self.flow_stuck(
                task_id,
                "Workroom hit a fault of its own while the workflow acted",
            );
        }
        self.flow_done(claim);
        // The end of the turn that set the list off told the person nothing, as the item was to go on.
        if after_turn {
            self.notice_after_wait(
                task_id,
                format!("ready-command-{task_id}-{n}"),
                "Its command has ended.",
            );
        }
        true
    }

    /// Whether the wait `n` begins now, asked with the item held; where it does, its row says from here on that the
    /// command runs.
    fn command_taken(&self, task_id: i64, n: i64) -> Taken {
        let Ok(task) = self.row("tasks", task_id) else {
            return Taken::Over;
        };
        let flow = Flow::of(&task);
        if !flow.is_wait(n) || TaskState::is_closed(&task) || !Self::on_own_workflow(&task) {
            return Taken::Over;
        }
        // The restart is being made: a command that began now would only be cut.
        if !self.command_may_begin(task_id, n)
            || self.command_comes_later(task_id)
            || self.check_line.holds_all()
        {
            return Taken::NotNow;
        }
        let begun = match self.command_goes_on(&task, &flow.0["running"]) {
            Ok(begun) => begun,
            Err(why) => {
                return Taken::No(format!(
                    "the command {} was not started: {why}",
                    shown(&flow.0["running"]["run"])
                ))
            }
        };
        let mut there = false;
        let written = self.db(|c| {
            flow_put_in(c, task_id, |f| {
                there = Flow(f.clone()).is_wait(n);
                if let Some(mark) = f["running"].as_object_mut().filter(|_| there) {
                    mark.remove("waits");
                    mark.insert("since".into(), json!(now()));
                    between::acts(f, &begun.at.trigger);
                }
            })
        });
        match written {
            Ok(()) if there => Taken::Begins(Box::new(begun)),
            Ok(()) => Taken::Over,
            Err(_) => Taken::NotNow,
        }
    }

    /// What the wait `mark` goes on with, as it was kept, or why it cannot.
    fn command_goes_on(&self, task: &Value, mark: &Value) -> Result<Begun, String> {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let text = |v: &Value| v.as_str().unwrap_or("").to_string();
        let kept = self.flow_kept(task_id, KEPT);
        let chain = Chain::of_kept(&kept["chain"])
            .filter(|_| kept["n"] == mark["n"])
            .ok_or("what its list was to go on with cannot be read")?;
        let trigger = text(&kept["trigger"]);
        let at = self
            .at_step(task, &trigger)?
            .filter(|at| at.step["id"] == mark["step"])
            .ok_or("the item is not in the step it is of")?;
        if kept["sha"] != json!(at.sha) {
            return Err("the item follows another version of the workflow now".into());
        }
        let value = at.step["on"][trigger.as_str()][chain.at]["run_command"].clone();
        if !value.is_object() || value["run"] != mark["run"] {
            return Err("it is not in its step any more".into());
        }
        let head = text(&kept["head"]);
        if head_of_task(task) != head {
            return Err("the item's branch is at another commit than the one it was to run on. Run the step again to run it on the work as it is now".into());
        }
        Ok(Begun {
            at,
            value,
            chain,
            head,
            person: text(&kept["person"]),
        })
    }

    /// The person stops the wait of the item's command. Nothing when it does not wait.
    pub(super) fn stop_command_wait(&self, task_id: i64) -> R<Option<&'static str>> {
        let until = std::time::Instant::now() + PRESS_WAIT;
        let _claim = loop {
            // The row first: a command that gets its place is in `commands` before its row says that it waits no more.
            let waits = self.waits_for_command(task_id);
            // Asked each time: who holds the item keeps it for as long as its command runs.
            if lock(&self.commands).contains_key(&task_id) {
                return self.stop_command(task_id);
            }
            if !waits {
                return Ok(None);
            }
            match self.flow_claim(task_id) {
                Ok(claim) => break claim,
                Err(busy) if std::time::Instant::now() >= until => return Err(busy),
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
            }
        };
        if !self.waits_for_command(task_id) {
            return Ok(None);
        }
        self.rec(
            "person",
            "workflow.stop",
            &subject(task_id),
            json!({"what": "run_command", "waited": true}),
        )
        .map_err(|e| no(500, e))?;
        self.command_wait_stopped(task_id);
        Ok(Some(stopped::COMMAND_WAIT))
    }

    /// The wait was stopped by the person, who has the item now.
    fn command_wait_stopped(&self, task_id: i64) {
        if self.command_ends(task_id, |_, _| ()) {
            self.flow_stuck(task_id, &format!("{STOPPED}. {GOES_ALONG}"));
        } else {
            self.flow_stuck(task_id, STOPPED);
        }
    }

    /// The wait cannot go on, and the item is the person's.
    fn command_wait_stuck(&self, task_id: i64, why: &str) {
        if self.command_ends(task_id, |_, _| ()) {
            self.flow_stuck(task_id, &goes_along(why));
        } else {
            self.flow_stuck(task_id, why);
        }
    }

    /// The command does not run, or was cut, and its list ends. What the person had said before and no agent was told is
    /// kept for the agent that starts next, in the order they said it: the message its list carried with all that came
    /// before it ([`keep_said`]), and the words of an outcome or a move with no message after them as `choice`. Says
    /// whether there is any, also to `put`, which writes what else becomes of the item's row; the caller tells the person.
    fn command_ends(&self, task_id: i64, put: impl FnOnce(&mut Value, bool)) -> bool {
        // In one step with the end of the mark: an end of Workroom in between loses nothing, and doubles nothing.
        let kept = self.db(|c| {
            let tx = db::write_tx(c)?;
            let task = db::one(
                &tx,
                "SELECT flow FROM tasks WHERE id = ?1",
                params![task_id],
            )?;
            let mark = task.map(|t| Flow::of(&t).0["running"].clone());
            if let Some(said) = list_said(&tx, task_id, &mark.unwrap_or_default())? {
                keep_said(&tx, task_id, Some(said))?;
            }
            let along = said_is_told_of(&tx, task_id)? || choice_waits(&tx, task_id)?;
            flow_put_in(&tx, task_id, |f| {
                f["running"] = Value::Null;
                put(f, along);
            })?;
            tx.commit().map_err(|e| format!("database: {e}"))?;
            Ok(along)
        });
        // Where that could not be written, the mark still has it.
        if kept.is_ok() {
            self.command_wait_over(task_id, None);
        }
        matches!(kept, Ok(true))
    }

    /// A list ended with `why` before an agent was told what the person said: the message `said` and the words of an outcome
    /// or a move are kept for the agent that starts next. Gives `why` with that said.
    pub(super) fn said_stays(&self, task_id: i64, said: Option<Comment>, why: String) -> String {
        self.said_is_kept(task_id, said);
        self.with_goes_along(task_id, why)
    }

    /// A list ended at rest, for the person to go on: a message it held stays with the item, and the conversation says so
    /// once. Of the words of an outcome or a move alone nothing is said, as they stand there with the choice.
    pub(super) fn said_rests(&self, task_id: i64, chain: &mut Chain) {
        let said = chain.comment.take();
        if said.is_none() && self.flow_kept(task_id, SAID)[UNSAID] != json!(true) {
            return;
        }
        let line = self.said_stays(task_id, said, String::new());
        if !line.is_empty() {
            self.tell(task_id, 0, &line);
        }
    }

    /// The message of a list whose end goes on with another one (after a check, say) is with the item from here on. The
    /// conversation does not say so yet: that is said where no agent comes of it ([`Self::with_goes_along`]).
    pub(super) fn said_for_later(&self, task_id: i64, chain: &mut Chain) {
        let Some(said) = chain.comment.take() else {
            return;
        };
        self.said_is_kept(task_id, Some(said));
        let sql = "UPDATE workflow_kept SET data = json_set(data, '$.' || ?3, json('true')) WHERE task_id = ?1 AND kind = ?2";
        let _ = self.db(|c| db::exec(c, sql, params![task_id, SAID, UNSAID]));
    }

    /// Keep the message `said` and the words of an outcome or a move ([`keep_said`]). A turn that runs may be telling the
    /// words of the choice just now (`choice_went`), so they stay as they are then; and nothing is kept for an item that was
    /// closed meanwhile.
    pub(super) fn said_is_kept(&self, task_id: i64, said: Option<Comment>) {
        let runs = !matches!(self.running_session(task_id), Ok(None));
        let kept = self.db(|c| {
            let tx = db::write_tx(c)?;
            let task = db::one(
                &tx,
                "SELECT state FROM tasks WHERE id = ?1",
                params![task_id],
            )?;
            if task.is_none_or(|t| TaskState::is_closed(&t)) {
                return Ok(());
            }
            let keep = if runs { keep_behind } else { keep_said };
            keep(&tx, task_id, said)?;
            tx.commit().map_err(|e| format!("database: {e}"))
        });
        if let Err(e) = kept {
            eprintln!(
                "workroom: what the person said in task {task_id} could not be kept: {}",
                e.text
            );
        }
    }

    /// The words that say of a turn which left the line without beginning, or of a list that ended without one, that a
    /// person's words are still there ([`GOES_ALONG`]); `said` as it is where none are kept.
    pub(in crate::engine) fn with_goes_along(&self, task_id: i64, said: String) -> String {
        match self.db(|c| said_is_told_of(c, task_id)) {
            Ok(true) if !said.contains(GOES_ALONG) => goes_along(&said),
            _ => said,
        }
    }

    /// The same for a move by hand of the item `was` into the step `to`: only where that ends what the words waited with
    /// (its agent's turn in the line, a command, a check, room in a step), and starts no agent.
    pub fn moved_goes_along(&self, was: &Value, to: &Value, said: String) -> String {
        let waited =
            !Flow::of(was).0["running"].is_null() || task_facts::room_wait(was).is_object();
        if !waited || starts_on_enter(to) || to["final"] == json!(true) {
            return said;
        }
        self.with_goes_along(was["id"].as_i64().unwrap_or(0), said)
    }

    /// A move or an outcome comes: each message that waits now keeps what the person said before that and no agent was told,
    /// `old` last (`Extra::ahead`). One that has it already is older still.
    pub(super) fn older_than_note(&self, task_id: i64, old: Option<String>) {
        let old = old.map_or(String::new(), |old| format!("\n\n{old}"));
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE queued SET extra = json_set(extra, '$.ahead', ltrim(COALESCE((SELECT json_extract(data, '$.text') \
                   FROM workflow_kept WHERE task_id = ?1 AND kind = ?2), '') || ?3, char(10))) \
                 WHERE task_id = ?1 AND json_extract(extra, '$.ahead') IS NULL",
                params![task_id, SAID, old],
            )
        });
    }

    /// The person's note comes with a move or an outcome after the message `said`, which is kept with what came before it.
    /// False where that could not be written.
    pub(super) fn said_before_note(&self, task_id: i64, said: Comment) -> bool {
        self.db(|c| {
            let tx = db::write_tx(c)?;
            keep_said(&tx, task_id, Some(said.clone()))?;
            tx.commit().map_err(|e| format!("database: {e}"))
        })
        .is_ok()
    }

    /// Where something is kept from before the words of an outcome or a move, those go behind it, to be told as one. Says
    /// whether they did. `older`: also where nothing is, for a message that is older than those words.
    pub(super) fn choice_behind_said(&self, task_id: i64, older: bool) -> bool {
        self.db(|c| {
            let tx = db::write_tx(c)?;
            let there = older || said_waits(&tx, task_id)?;
            if there {
                keep_said(&tx, task_id, None)?;
            }
            tx.commit().map_err(|e| format!("database: {e}"))?;
            Ok(there)
        })
        .unwrap_or(false)
    }

    /// The turn that took it ([`take_said_before`]) never ran: it is kept for the next one.
    pub(in crate::engine) fn said_before_back(&self, task_id: i64, said: &Comment) {
        self.flow_keep(task_id, SAID, &comment_kept(said));
    }

    /// The person's message that waits with the item, for a move or an outcome that takes it over: with it for room in a
    /// step, or with its command.
    pub(in crate::engine) fn message_that_waits(&self, task: &Value) -> Option<Comment> {
        self.room_message(task).or_else(|| self.command_said(task))
    }

    /// The message a waiting command's list had still to tell an agent.
    fn command_said(&self, task: &Value) -> Option<Comment> {
        let id = task["id"].as_i64()?;
        self.db(|c| wait_in(c, id)).ok()??.1
    }

    /// The wait is over (that of the number `n`, where one is given: another may have begun since): of what its list
    /// carried only the number is of use, for the next wait to have another.
    pub(super) fn command_wait_over(&self, task_id: i64, n: Option<i64>) {
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE workflow_kept SET data = json_object('n', json_extract(data, '$.n')) \
                 WHERE task_id = ?1 AND kind = ?2 AND (?3 IS NULL OR json_extract(data, '$.n') = ?3)",
                params![task_id, KEPT, n],
            )
        });
    }

    /// A message of the person's comes before the command that waits, which then does not run: a new one, or the waiting
    /// one `queued`. What they said before and no agent was told goes with it: the message that set the list off (put
    /// before the words of `queued`; given for a new one), and what they said with an outcome or a move
    /// ([`Self::choice_with_message`]). Gives the wait, for a message that cannot go after all
    /// ([`Self::command_wait_back`]); one that went is followed by [`Self::command_gave_way`].
    pub(in crate::engine) fn message_comes_first(
        &self,
        task_id: i64,
        queued: Option<i64>,
    ) -> R<Option<TakenOver>> {
        // With the database held, as at the command's start: whichever comes first, the other finds nothing to do. The
        // mark goes last: an end of Workroom in between loses nothing.
        let was = self.db(|c| {
            let Some((wait, said)) = wait_in(c, task_id)? else {
                return Ok(None);
            };
            let mut before = None;
            if let (Some(id), Some(said)) = (queued, said.clone()) {
                let row = db::one(
                    c,
                    "SELECT text, extra FROM queued WHERE id = ?1 AND task_id = ?2",
                    params![id, task_id],
                )?;
                if let Some(row) = row {
                    let since = row["text"].as_str().unwrap_or("").to_string();
                    let (text, extra) = said_since(said, (since, composer::Extra::whole_in(&row)));
                    db::exec(
                        c,
                        "UPDATE queued SET text = ?1, extra = ?2 WHERE id = ?3",
                        params![text, extra.stored_whole().to_string(), id],
                    )?;
                    before = Some((id, row));
                }
            }
            flow_put_in(c, task_id, |f| f["running"] = Value::Null)?;
            Ok(Some(TakenOver {
                wait,
                said,
                queued: before,
            }))
        })?;
        // Whoever got its place just now sees that and lets the item go.
        if was.is_some() && !self.is_making(task_id) {
            drop(self.flow_claim_wait(task_id));
        }
        Ok(was)
    }

    /// The message went, and the command that waited does not run: said in the conversation and the record.
    pub(in crate::engine) fn command_gave_way(&self, task_id: i64, over: &TakenOver) {
        self.command_wait_over(task_id, over.wait["n"].as_i64());
        self.happened(
            "person",
            "workflow.stop",
            &subject(task_id),
            json!({"what": "run_command", "waited": true, "by": "message", "step": over.wait["step"], "run": over.wait["run"]}),
        );
        let advice = if self.message_runs_it(task_id, &over.wait) {
            ""
        } else {
            " Run this step again to run it."
        };
        self.tell(
            task_id,
            0,
            &format!(
                "The workflow's command {} did not run: it waited for its place, and your message came first.{advice}",
                shown(&over.wait["run"])
            ),
        );
    }

    /// Whether a message to the item, in the step of the wait `wait`, sets off that very command first. Read from the
    /// workflow: the message's list runs in a thread of its own, and may not have come to its wait yet, or be past it.
    fn message_runs_it(&self, task_id: i64, wait: &Value) -> bool {
        let Ok(mut task) = self.row("tasks", task_id) else {
            return false;
        };
        task["step"] = wait["step"].clone();
        self.takes_comment(&task).unwrap_or(false)
            && matches!(self.at_step(&task, "comment"), Ok(Some(at))
                if at.step["on"]["comment"][0]["run_command"]["run"] == wait["run"])
    }

    /// The message did not go: the command waits as before, unless the item went on meanwhile.
    pub(in crate::engine) fn command_wait_back(self: &Arc<Self>, task_id: i64, over: TakenOver) {
        let TakenOver { wait, queued, .. } = over;
        if let Some((id, row)) = queued {
            let _ = self.db(|c| {
                db::exec(
                    c,
                    "UPDATE queued SET text = ?1, extra = ?2 WHERE id = ?3",
                    params![row["text"].as_str(), row["extra"].as_str(), id],
                )
            });
        }
        let Some(_claim) = self.flow_claim_wait(task_id) else {
            return;
        };
        self.flow_put(task_id, |f| {
            let rests = f["running"].is_null() && f["waiting"].as_str().unwrap_or("").is_empty();
            if rests {
                f["running"] = wait;
            }
        });
        self.command_asks(task_id);
    }

    /// The end of the last Workroom cut the item's command, whose mark is `was`. Where its step says that it may run
    /// again, it waits for its place anew, and runs from the start on the same commit; else, and after too many ends in
    /// a row that nobody asked for (`cuts.rs`), it is the person's, and what its list had still to tell stays with the item.
    pub(super) fn command_cut(&self, task_id: i64, step: &Value, was: &Value) {
        let run = shown(&was["run"]);
        let unasked = was["cut_why"].as_str().unwrap_or("").is_empty();
        let cuts = was[CUTS].as_i64().unwrap_or(0) + i64::from(unasked);
        let again = was["again"] == json!(true);
        if again && cuts < MOST_CUTS_IN_A_ROW {
            self.flow_put(task_id, |f| {
                f["running"]["waits"] = json!(true);
                f["running"][CUTS] = json!(cuts);
                f["running"]["cut_why"] = json!("");
            });
            self.note(
                task_id,
                "workroom",
                "workflow.interrupted",
                json!({"step": step, "was_running": was, "run_again": true, "principal": "workroom"}),
            );
            self.tell(
                task_id,
                0,
                &format!("Workroom was restarted while the workflow's command {run} ran. Its step says that it is safe to run again, so it runs again from the start."),
            );
            return;
        }
        let how = "Look at what it did, then run this step again, move the item, choose an outcome or write to it to go on";
        let mut why = if again {
            format!("Workroom stopped {cuts} times in a row while the workflow's command ran, and nobody had asked it to. The command may be the cause, so it is not run again by itself: {run}. {how}")
        } else {
            format!("Workroom was restarted while a command of the workflow ran. It was cut in the middle, and nobody can tell how much of it was done, so it was not run again: {run}. {how}")
        };
        self.command_ends(task_id, |f, along| {
            if along {
                why = format!("{why}. {GOES_ALONG}");
            }
            f["waiting"] = json!("flagged");
            f["why"] = json!(why);
        });
        self.interrupted(task_id, step, was, &why);
        self.notice_command_cut(task_id, was["since"].as_i64().unwrap_or(0), &why);
    }

    /// Workroom is about to end and knows why: each command of a workflow that runs keeps the reason, as each turn does
    /// (`cuts.rs`). Not one of the tasks `back`, whose mark is of the end before this one.
    pub(in crate::engine) fn commands_cut_on_purpose(&self, why: &str, back: &[i64]) {
        let back: Vec<String> = back.iter().map(i64::to_string).collect();
        let _ = self.db(|c| {
            db::exec(
                c,
                &format!(
                    "UPDATE tasks SET flow = json_set(flow, '$.running.cut_why', ?1) WHERE id NOT IN ({}) AND CASE WHEN json_valid(flow) \
                     THEN json_extract(flow, '$.running.action') = 'run_command' AND json_extract(flow, '$.running.waits') IS NULL \
                     AND COALESCE(json_extract(flow, '$.running.cut_why'), '') = '' END",
                    back.join(", ")
                ),
                params![why],
            )
        });
    }

    /// Whether a restart that cuts what the task runs now leaves nothing undone: false while its workflow runs a command
    /// that its step does not let run again.
    pub(in crate::engine) fn runs_again_after_restart(&self, task_id: i64) -> bool {
        self.row("tasks", task_id).is_ok_and(|t| {
            let flow = Flow::of(&t);
            let runs = &flow.0["running"];
            runs["action"] != "run_command"
                || flow.waits_for_command()
                || runs["again"] == json!(true)
        })
    }
}

const STOPPED: &str = "you stopped its wait for a place for its command, which did not run";
pub(in crate::engine) const GOES_ALONG: &str =
    "What you wrote before goes to the agent that starts next";
/// The mark of kept words of which the conversation has not said so yet ([`Engine::said_for_later`]).
const UNSAID: &str = "unsaid";

/// `said` with [`GOES_ALONG`] as its last sentence.
fn goes_along(said: &str) -> String {
    let stop = match said.is_empty() || said.ends_with(['.', '!', '?']) {
        true => "",
        false => ".",
    };
    format!("{said}{stop} {GOES_ALONG}.").trim_start().into()
}

/// A command's words as a person reads them.
fn shown(run: &Value) -> String {
    let words: Vec<String> = run
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(agent::accounts::shell_word)
        .collect();
    format!("`{}`", clip(&words.join(" "), 200))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn whole() -> Chain {
        let extra = composer::Extra {
            images: vec![("image/png".into(), "aGk=".into(), "a.png".into())],
            files: vec![("list.txt".into(), "one, two".into())],
            docs: vec![composer::Doc {
                name: "b.pdf".into(),
                kind: "application/pdf".into(),
                data: "aGk=".into(),
                size: 2,
                ..Default::default()
            }],
            preface: "It was reopened.".into(),
            ..Default::default()
        };
        Chain {
            cause: Cause::event("turn:7".into(), "turn_end"),
            moves: 3,
            at: 2,
            reported: Some(Ok(Reported {
                word: "ok".into(),
                from: "command",
            })),
            about: Some(("abc".into(), BY_COMMAND)),
            stale: Some("moved".into()),
            may_ask_again: true,
            comment: Some(("Look at this.".into(), extra)),
            came: Some("from there".into()),
            capped: Some("too often".into()),
            command: Some("it said ok".into()),
            told_check: true,
            beside: json!({"word": "done"}),
            no_try: true,
            over: true,
        }
    }

    #[test]
    fn what_a_list_carries_is_kept_whole_and_read_back_whole() {
        // Written and read as the database has it.
        let round = |c: &Chain| {
            let v: Value = serde_json::from_str(&c.kept().to_string()).unwrap();
            Chain::of_kept(&v).unwrap()
        };
        let back = round(&whole());
        // The debug words of `Extra` show each of its fields.
        assert_eq!(
            format!("{:?}", back.comment),
            format!("{:?}", whole().comment)
        );
        assert_eq!(back.kept(), whole().kept());
        assert_eq!(back.about, whole().about);
        assert_eq!(back.reported, whole().reported);
        // Nothing of it is the value a new one has, so a field that is not kept would be seen here.
        let (new, all) = (Chain::new(Cause::person("move")).kept(), whole().kept());
        for (field, value) in all.as_object().unwrap() {
            assert_ne!(&new[field], value, "{field}");
        }
        let why = Chain {
            reported: Some(Err("it said nothing".into())),
            ..whole()
        };
        assert_eq!(round(&why).reported, why.reported);
        assert_eq!(round(&Chain::new(Cause::person("move"))).kept(), new);
        // One that cannot be read is no list to go on with.
        assert!(Chain::of_kept(&Value::Null).is_none());
        let mut odd = all.clone();
        odd["about"]["looked"] = json!("somebody");
        assert!(Chain::of_kept(&odd).is_none());
    }

    /// An item in a step whose command waits, as the wait `n`, with nothing that asks for its place.
    fn waiting(dir: &testdir::TestDir, step: Value) -> (Arc<Engine>, i64) {
        let e = crate::engine::tests::engine_in(
            dir,
            "[machine]\ncommands = \"3\"\ncommand_memory = \"0\"\n",
        );
        let facts = crate::consent::Facts::of_agents(&e.agents(), &e.home);
        e.accept_consent(&crate::consent::hash(&facts)).unwrap();
        let parsed = json!({"id": "w", "name": "w", "start": "go", "steps": [step, {"id": "late", "name": "Late", "category": "waiting"}]});
        let task = e
            .db(|c| {
                db::exec(
                    c,
                    "INSERT INTO workflow_versions (sha, workflow, text, parsed, created_ts) VALUES ('w1', 'w', '', ?1, 1)",
                    params![parsed.to_string()],
                )?;
                let project = project_folder::for_a_test(c, "p", "/tmp/no-such-project")?;
                db::insert(
                    c,
                    "INSERT INTO tasks (project_id, title, prompt, state, created_ts, workflow, workflow_sha, step, step_ts) \
                     VALUES (?1, 't', 'p', 'idle', 1, 'w', 'w1', 'go', 1)",
                    params![project],
                )
            })
            .unwrap();
        let kept = json!({"n": 4, "trigger": "enter", "sha": "w1", "head": "", "person": "", "chain": Chain::new(Cause::person("move")).kept()});
        e.flow_keep(task, KEPT, &kept);
        e.flow_put(task, |f| {
            f["running"] = json!({"action": "run_command", "step": "go", "run": ["make"], "since": 1, "waits": true, "n": 4, "again": false, "cuts": 0});
        });
        (e, task)
    }

    fn go() -> Value {
        json!({"id": "go", "name": "Go", "category": "active", "on": {"enter": [{"run_command": {"run": ["make"], "timeout": 9}}]}})
    }

    fn flow(e: &Engine, task: i64) -> Value {
        Flow::of(&e.row("tasks", task).unwrap()).0
    }

    /// A turn that runs may be telling the words of the choice, and an item that was closed meanwhile is told nothing.
    #[test]
    fn what_a_refused_start_was_to_tell_is_kept_but_for_what_a_turn_tells_or_a_closed_item() {
        let dir = testdir::TestDir::new("wr", "said-stays");
        let (e, task) = waiting(&dir, go());
        let set = |sql: &str| {
            e.db(|c| db::exec(c, sql, params![task])).unwrap();
        };
        let choose = || e.flow_keep(task, "choice", &json!({"word": "ok", "message": "green"}));
        let stays = |text: &str| {
            let said = Some((text.to_string(), composer::Extra::default()));
            e.said_stays(task, said, "no".into())
        };
        let kept = || e.flow_kept(task, SAID)["text"].clone();
        assert_eq!(e.said_stays(task, None, "no".into()), "no", "nothing kept");
        set("INSERT INTO sessions (task_id, agent, role, state, created_ts) VALUES (?1, 'a', 'author', 'running', 1)");
        choose();
        assert_eq!(stays("blue"), format!("no. {GOES_ALONG}."));
        assert_eq!(kept(), "blue");
        assert_eq!(e.flow_kept(task, "choice")["message"], "green");
        set("UPDATE sessions SET state = 'idle' WHERE task_id = ?1");
        stays("pink");
        assert_eq!(
            kept(),
            "blue\n\nThe person chose ok: green\n\nThe person wrote:\n\npink"
        );
        assert!(e.flow_kept(task, "choice").is_null());
        set("DELETE FROM workflow_kept WHERE task_id = ?1");
        set("UPDATE tasks SET state = 'discarded' WHERE id = ?1");
        assert_eq!(stays("blue"), "no");
        assert!(kept().is_null());
    }

    /// Someone else than the person starts an item whose message waits for room: the step's list begins anew there, and its
    /// agent cannot start here.
    #[test]
    fn a_message_that_waited_for_room_outlasts_a_start_by_another() {
        let dir = testdir::TestDir::new("wr", "said-started-by-another");
        let (e, task) = waiting(
            &dir,
            json!({"id": "go", "name": "Go", "category": "backlog"}),
        );
        let parsed = json!({"id": "w", "name": "w", "start": "go", "steps": [
            {"id": "go", "name": "Go", "category": "backlog"},
            {"id": "desk", "name": "Desk", "category": "active", "on": {"enter": ["start_agent"]}}]});
        e.db(|c| {
            db::exec(
                c,
                "UPDATE workflow_versions SET parsed = ?1",
                params![parsed.to_string()],
            )?;
            db::exec(
                c,
                "UPDATE tasks SET state = 'new' WHERE id = ?1",
                params![task],
            )
        })
        .unwrap();
        e.flow_put(task, |f| {
            *f = json!({"room": {"begins": false, "to": "desk", "at": 5}})
        });
        e.flow_keep(
            task,
            "room_message",
            &json!({"at": 5, "text": "blue", "extra": {}}),
        );
        assert!(e.flow_begins(task, "lead").ok().unwrap());
        let until = std::time::Instant::now() + Duration::from_secs(20);
        while flow(&e, task)["waiting"] != "flagged" {
            assert!(
                std::time::Instant::now() < until,
                "its agent did not fail to start"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(e.row("tasks", task).unwrap()["step"], "desk");
        assert_eq!(e.flow_kept(task, SAID)["text"], "blue");
        assert!(flow(&e, task)["why"]
            .as_str()
            .unwrap()
            .ends_with(&format!("{GOES_ALONG}.")));
    }

    /// The place is given at the very moment a person takes the item over.
    #[test]
    fn a_command_taken_over_as_it_gets_its_place_does_not_start_and_writes_nothing() {
        let dir = testdir::TestDir::new("wr", "command-taken-over");
        let (e, task) = waiting(&dir, go());
        let never = || false;
        let place = || {
            e.heavy_place(task, "The workflow's command", &never, &|| {})
                .unwrap()
        };
        // The person holds the item: it does not start over them, and asks again.
        let held = e.flow_claim(task).ok().unwrap();
        assert!(!e.command_begins(task, 4, place()));
        assert_eq!(flow(&e, task)["running"]["waits"], true);
        drop(held);
        // They have it now, with what they did in the row: a stop, a move, another wait of the same step.
        let another =
            json!({"action": "run_command", "step": "go", "run": ["make"], "waits": true, "n": 5});
        for (what, row) in [
            (
                "a stop",
                json!({"running": null, "waiting": "flagged", "why": "stopped"}),
            ),
            ("a move", json!({"running": null, "waiting": ""})),
            ("a new wait", json!({ "running": another })),
        ] {
            e.flow_put(task, |f| *f = row.clone());
            let events = || {
                e.db(|c| {
                    db::one(
                        c,
                        "SELECT COUNT(*) AS n FROM events WHERE task_id = ?1",
                        params![task],
                    )
                })
                .unwrap()
            };
            let before = events();
            assert!(e.command_begins(task, 4, place()), "{what}: it is over");
            assert_eq!(flow(&e, task), row, "{what}");
            assert_eq!(events(), before, "{what}: nothing is said");
            assert!(lock(&e.commands).is_empty() && lock(&e.flowing).is_empty());
        }
    }

    /// A press of Stop on an item that the workflow holds and goes on holding, until `then` has happened. Gives its
    /// answer, for each stop in the record whether it was of a wait, and how many lines the conversation has.
    fn pressed_while_held(
        (e, task): (&Arc<Engine>, i64),
        then: impl FnOnce(Claim) -> Option<Claim>,
    ) -> (R<Option<&'static str>>, Vec<bool>, i64) {
        let held = e.flow_claim(task).ok().unwrap();
        let (at_its_place, pressed) = std::sync::mpsc::channel();
        let (me, began) = (e.clone(), std::time::Instant::now());
        let press = std::thread::spawn(move || {
            at_its_place.send(()).unwrap();
            me.stop_command(task)
        });
        pressed.recv().unwrap();
        // What must not happen: an answer while the item is held and its command waits.
        std::thread::sleep(Duration::from_millis(300));
        assert!(!press.is_finished(), "it is answered with the item held");
        let still_held = then(held);
        let answer = press.join().unwrap();
        assert!(began.elapsed() < PRESS_WAIT, "it waited the whole time");
        drop(still_held);
        let stops = e
            .record_entries(Some(task), Some("workflow.stop"), 9)
            .unwrap();
        let stops = stops["entries"].as_array().unwrap().iter();
        let stops = stops.map(|s| s["detail"]["waited"] == true).collect();
        let lines = "SELECT COUNT(*) AS n FROM events WHERE task_id = ?1 AND kind = 'note'";
        let lines = e.db(|c| db::one(c, lines, params![task])).unwrap().unwrap();
        (answer, stops, lines["n"].as_i64().unwrap())
    }

    #[test]
    fn a_stop_waits_for_who_holds_the_item_for_a_moment() {
        let dir = testdir::TestDir::new("wr", "command-stop-held");
        let (e, task) = waiting(&dir, go());
        let (answer, stops, lines) = pressed_while_held((&e, task), |held| {
            drop(held);
            None
        });
        assert_eq!(answer.unwrap(), Some(stopped::COMMAND_WAIT));
        assert_eq!((stops, lines), (vec![true], 1));
        assert_eq!(flow(&e, task)["why"], STOPPED);
    }

    /// Who holds the item keeps it for as long as the command runs.
    #[test]
    fn a_stop_that_waits_ends_the_command_that_gets_its_place_meanwhile() {
        let dir = testdir::TestDir::new("wr", "command-stop-begins");
        let (e, task) = waiting(&dir, go());
        let stop = Arc::new(AtomicBool::new(false));
        let (answer, stops, lines) = pressed_while_held((&e, task), |held| {
            // As `command_begins` does.
            lock(&e.commands).insert(task, stop.clone());
            e.command_taken(task, 4);
            Some(held)
        });
        assert_eq!(answer.unwrap(), Some(stopped::COMMAND));
        assert!(stop.load(Ordering::SeqCst));
        assert_eq!((stops, lines), (vec![false], 1));
    }

    /// A command that could not begin is taken out of the list, and only then asks whether it was to stop: each Stop
    /// that was told "yes" has to be there by then, however close the two come.
    #[test]
    fn a_stop_that_is_answered_is_seen_by_the_command_that_could_not_begin() {
        let dir = testdir::TestDir::new("wr", "command-stop-seen");
        let (e, task) = waiting(&dir, go());
        let both = std::sync::Barrier::new(2);
        for _ in 0..20_000 {
            let stop = Arc::new(AtomicBool::new(false));
            lock(&e.commands).insert(task, stop.clone());
            let (answered, seen) = std::thread::scope(|s| {
                let press = s.spawn(|| {
                    both.wait();
                    e.command_told_to_stop(task)
                });
                both.wait();
                lock(&e.commands).remove(&task);
                let seen = stop.load(Ordering::SeqCst);
                (press.join().unwrap(), seen)
            });
            assert_eq!(answered, seen, "a Stop was answered and not seen");
        }
    }

    #[test]
    fn a_stop_after_the_program_has_ended_still_ends_the_list() {
        let dir = testdir::TestDir::new("wr", "command-stop-late");
        let (e, task) = waiting(&dir, go());
        for pressed in [true, false] {
            let stop = Arc::new(AtomicBool::new(false));
            lock(&e.commands).insert(task, stop.clone());
            assert!(!pressed || e.command_told_to_stop(task));
            let ran = e.command_leaves(
                task,
                &stop,
                Fenced {
                    end: FencedEnd::Ended(Outcome::Program(0)),
                    output: "built".into(),
                    said: Vec::new(),
                },
            );
            assert_eq!(matches!(ran.end, FencedEnd::Stopped), pressed);
            assert_eq!(ran.output, "built");
            assert!(!e.command_told_to_stop(task), "it takes no Stop any more");
        }
    }

    /// An old wait looks at the item for a moment although another has taken over: a Stop in that moment finds the old
    /// one's flag, and is for the command that waits now.
    #[test]
    fn a_stop_told_to_an_old_wait_ends_the_one_that_took_over() {
        let dir = testdir::TestDir::new("wr", "command-stop-old-wait");
        let (e, task) = waiting(&dir, go());
        let never = || false;
        let another = flow(&e, task)["running"].clone();
        let mut met = false;
        for _ in 0..500 {
            e.flow_put(task, |f| {
                *f = json!({ "running": another });
                f["running"]["n"] = json!(5);
            });
            let place = e.heavy_place(task, "The workflow's command", &never, &|| {});
            let over = AtomicBool::new(false);
            met = std::thread::scope(|s| {
                let press = s.spawn(|| {
                    while !over.load(Ordering::SeqCst) {
                        if e.command_told_to_stop(task) {
                            return true;
                        }
                    }
                    false
                });
                assert!(e.command_begins(task, 4, place.unwrap()));
                over.store(true, Ordering::SeqCst);
                press.join().unwrap()
            });
            let waits = e.waits_for_command(task);
            assert_eq!(waits, !met, "a Stop was answered and the command waits on");
            if met {
                break;
            }
        }
        assert!(met, "the two never met");
        assert_eq!(flow(&e, task)["why"], STOPPED);
    }

    #[test]
    fn a_stop_that_waits_finds_nothing_once_the_command_waits_no_more() {
        let dir = testdir::TestDir::new("wr", "command-stop-over");
        let (e, task) = waiting(&dir, go());
        let (answer, stops, lines) = pressed_while_held((&e, task), |held| {
            e.flow_put(task, |f| f["running"] = Value::Null);
            Some(held)
        });
        assert_eq!(answer.unwrap(), None);
        assert_eq!((stops, lines), (vec![], 0));
    }

    #[test]
    fn a_command_whose_start_cannot_be_written_does_not_start() {
        let dir = testdir::TestDir::new("wr", "command-not-written");
        let (e, task) = waiting(&dir, go());
        e.db(|c| {
            c.execute_batch(
                "CREATE TRIGGER full BEFORE UPDATE OF flow ON tasks BEGIN SELECT RAISE(ABORT, 'full'); END",
            )
            .map_err(|e| e.to_string())
        })
        .unwrap();
        assert!(matches!(e.command_taken(task, 4), Taken::NotNow));
        assert_eq!(flow(&e, task)["running"]["waits"], true);
        e.db(|c| {
            c.execute_batch("DROP TRIGGER full")
                .map_err(|e| e.to_string())
        })
        .unwrap();
        assert!(matches!(e.command_taken(task, 4), Taken::Begins(_)));
        assert_eq!(flow(&e, task)["running"]["waits"], Value::Null);
        // Once is all: the same wait does not begin a second time.
        assert!(matches!(e.command_taken(task, 4), Taken::Over));
    }

    #[test]
    fn a_wait_that_does_not_fit_its_step_any_more_is_the_persons() {
        let dir = testdir::TestDir::new("wr", "command-does-not-fit");
        let (e, task) = waiting(&dir, go());
        let no = |change: &dyn Fn(&mut Value)| {
            let was = e.flow_kept(task, KEPT);
            let mut kept = was.clone();
            change(&mut kept);
            e.flow_keep(task, KEPT, &kept);
            let taken = e.command_taken(task, 4);
            e.flow_keep(task, KEPT, &was);
            match taken {
                Taken::No(why) => why,
                _ => panic!("it did not go to the person"),
            }
        };
        assert!(no(&|k| k["head"] = json!("abc")).contains("another commit"));
        assert!(no(&|k| k["sha"] = json!("w0")).contains("another version"));
        assert!(no(&|k| k["chain"]["at"] = json!(1)).contains("not in its step"));
        assert!(no(&|k| k["n"] = json!(3)).contains("cannot be read"));
        assert_eq!(flow(&e, task)["running"]["waits"], true);
    }

    /// What goes by itself keeps off an item whose command waits, and a person is told to wait for it or to stop it.
    #[test]
    fn a_waiting_command_counts_as_at_work() {
        let dir = testdir::TestDir::new("wr", "command-at-work");
        let mut step = go();
        step["stall_secs"] = json!(60);
        step["stall_after"] = json!("1m");
        step["on_stall"] = json!("late");
        step["on"]["children_done"] = json!(["wait_for_person"]);
        let (e, task) = waiting(&dir, step);
        let at = || e.row("tasks", task).unwrap()["step"].clone();
        // The step's time limit does not count a wait for the machine against the item.
        e.stall_tick(100_000);
        assert_eq!(at(), "go");
        // Another agent's message and a waiting one stay in their line; Finish, Discard and a start are refused.
        assert!(e.row_at_rest(task).is_err() && e.not_while_flowing(task).is_err());
        assert!(e.discard(task).unwrap_err().text.contains("or stop it"));
        assert_eq!(e.row("tasks", task).unwrap()["state"], "idle");
        assert!(e.goes_on_by_itself(task));
        let answer = e.stop(task).unwrap();
        assert_eq!(answer["stopped"], json!(["command_wait"]));
        assert!(flow(&e, task)["why"]
            .as_str()
            .unwrap()
            .contains("you stopped its wait"));
        assert!(e.row_at_rest(task).is_ok() && !e.goes_on_by_itself(task));
        assert_eq!(e.stop(task).unwrap_err().status, 409);
        e.stall_tick(200_000);
        assert_eq!(at(), "late", "from then on the time limit counts");
    }

    #[test]
    fn only_a_command_that_runs_keeps_why_it_was_cut_and_only_the_setting_brings_it_back() {
        let dir = testdir::TestDir::new("wr", "command-cut-why");
        let (e, task) = waiting(&dir, go());
        let why = || flow(&e, task)["running"]["cut_why"].clone();
        e.commands_cut_on_purpose("to update it", &[]);
        assert!(why().is_null(), "it waits: nothing of it is cut");
        assert!(e.runs_again_after_restart(task));
        e.flow_put(task, |f| f["running"]["waits"] = Value::Null);
        assert!(!e.runs_again_after_restart(task));
        e.commands_cut_on_purpose("to update it", &[task]);
        assert!(why().is_null());
        e.commands_cut_on_purpose("to update it", &[]);
        e.commands_cut_on_purpose("again", &[]);
        assert_eq!(why(), "to update it");
        // Three that nobody asked for, with one that somebody did among them.
        e.flow_put(task, |f| f["running"]["again"] = json!(true));
        assert!(e.runs_again_after_restart(task));
        let mut cuts = Vec::new();
        for asked in [true, false, false] {
            let mut was = flow(&e, task)["running"].clone();
            was["cut_why"] = json!(if asked { "to update it" } else { "" });
            e.command_cut(task, &json!("go"), &was);
            cuts.push(flow(&e, task)["running"]["cuts"].clone());
        }
        assert_eq!(cuts, [0, 1, 2]);
        assert!(e.waits_for_command(task));
        let was = flow(&e, task)["running"].clone();
        e.command_cut(task, &json!("go"), &was);
        let f = flow(&e, task);
        assert!(f["running"].is_null() && f["waiting"] == "flagged");
        assert!(f["why"].as_str().unwrap().contains("3 times in a row"));
    }
}
