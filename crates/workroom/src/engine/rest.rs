//! An account that reached its usage limit rests until the limit resets.
//!
//! Claude Code says so in its own words while a turn runs: a `rate_limit_event` line whose `status` is `rejected`
//! (and that is not running on paid overage) names the window (`five_hour`, `seven_day`, ...) and when it resets.
//! The turn then fails. Workroom:
//! - keeps the account as resting until that time (`account_rest`), says so on the item and in the record
//!   (`account.rest`), and shows it with the account (`/api/accounts`);
//! - refuses, with that time, to start another turn on the account while it rests, as a used-up budget does, so no
//!   turn is sent only to be turned away; a person's message to an item on it waits in the item's line instead, and
//!   goes by itself once the limit has reset. So does the start of a workflow's step, in the line of turns (`turn_line.rs`);
//! - starts the cut turn again by itself once the limit has reset (`resume_after_limit`, looked at with the
//!   schedules), on the same account and in the same conversation, once: with the request as it first was, for
//!   whoever started it, and on the chain of messages between agents it was on. A turn that was such a start
//!   already, and is cut again, is not started a third time. Until then nothing that follows a turn runs for the
//!   cut one: no check, no workflow outcome, no queued or waiting message. A person who starts a turn on the item
//!   meanwhile (on another account), or finishes it, takes that over. When the start is refused at the reset (the
//!   account was limited again meanwhile, a budget is used up), it is tried again later rather than dropped.
//!
//! When the program gives no time, the account rests for an hour.
//!
//! Work moves to another account only where the person said so: `agent.fallback` lists accounts in order, and an
//! item on one of them whose account rests goes on with the next that does not rest and that the settings offer
//! (`fall_back`, before each turn), in a new conversation in the same work; the cut turn then starts again at once
//! instead of at the reset. With no list, or no account free, the item waits for its own account's reset.
//! The same list serves an account whose model server is off, but then only from one server of the person's own to
//! another (`fallback_from`).

use super::*;

/// How long an account rests when the program said it is limited but not until when.
pub const UNKNOWN_REST_SECS: i64 = 3600;
/// The longest rest kept: a later time given by a program is read as this.
pub const MOST_REST_SECS: i64 = 8 * 24 * 3600;
/// How long after the reset the cut turn is started again, so the first request is not early by a clock's skew.
pub const AFTER_RESET_SECS: i64 = 15;
/// How long after a refused start at the reset the cut turn is tried again, and how often, before it is left to
/// the person.
pub(super) const RETRY_SECS: i64 = 600;
pub(super) const MOST_TRIES: i64 = 6;
/// A turn that goes on by itself and is put off for longer than this says so in the conversation.
pub(super) const WORTH_SAYING_SECS: i64 = 60;
/// How the outcome of a turn that a restart cut ends while it is to start again by itself (`recover.rs`), and what
/// takes its place when that start is not to come any more. Kept in the database, so `database/put_back.rs` has both.
pub(super) const GOES_ON: &str = "; it goes on by itself";
const DID_NOT_GO_ON: &str = "; it did not go on by itself";

/// A turn that Workroom starts again by itself after its account's usage limit cut it: the chain of messages
/// between agents the cut turn was on (0 when none), so that a message the new turn sends goes one hop further
/// along it.
#[derive(Clone, Debug, Default)]
pub struct AfterLimit {
    pub chain: i64,
    pub hop: i64,
}

/// The move of an item to another account of `agent.fallback`, and until when the one it leaves rests: not known where
/// that one's model server is off.
#[derive(Default)]
pub(super) struct Moved {
    pub from: String,
    pub to: String,
    pub until: Option<i64>,
    /// The kept part of its plan is why, and not a rest or a server that is off.
    pub kept: Option<kept_for_me::KeptBack>,
    /// The agent goes on there in the conversation it wrote the work in.
    pub back: bool,
}

/// What a turn asked: its prompt, or, for a turn that started a cut one again with words around it, what was asked
/// first.
pub(super) fn asked(ctx: &TurnCtx) -> &str {
    if ctx.extra.request.is_empty() {
        &ctx.prompt
    } else {
        &ctx.extra.request
    }
}

/// A request that is one of the agent's own commands (`/compact`): sent again as it was, since an agent takes a command
/// only at the start of its prompt. Words around it would make it a message, read as one (with the whole conversation,
/// which is what the command was to spare).
pub fn is_agent_command(request: &str) -> bool {
    // `/compact`, `/skill:name`, `/review-pr`: a word after the slash, not a path (`/srv/x is broken`).
    let word = request.split_whitespace().next().unwrap_or("");
    word.strip_prefix('/').is_some_and(|name| {
        name.starts_with(|c: char| c.is_ascii_alphabetic())
            && name
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':' | '.'))
    })
}

/// The kept turns that [`Engine::resume_tick`] did not start, and that the person is told of.
#[derive(Default)]
pub(super) struct NotStarted {
    /// They wait for a later reset now: the task, the session and when each starts.
    pub later: Vec<(i64, i64, i64)>,
    pub given_up: Vec<GivenUp>,
}

/// A kept turn that was refused each time it was to start, [`MOST_TRIES`] times: Workroom tries no more.
pub(super) struct GivenUp {
    pub task_id: i64,
    pub sid: i64,
    /// The turn that was cut. For one that was held for a restart it is the newest of any task.
    pub cut_turn: i64,
    /// What it waited for, as a note about it begins.
    pub since: &'static str,
    /// Why it was refused the last time.
    pub why: String,
}

/// Why a cut turn was to start again, as a note about it begins.
fn why_again(restart: bool) -> &'static str {
    if restart {
        "Workroom has started again after a restart"
    } else {
        "The account can be used again"
    }
}

/// How it is told that its work is there: to another agent, and to the same one. In a new copy it may not be
/// (`new_copy.rs`).
pub(super) const NOTHING_LOST: [&str; 2] = [
    "Nothing of the work is lost: go on from where it is.",
    "Nothing is lost: go on from where you were.",
];

/// What the agent is told when the turn its account's usage limit cut starts again.
pub(super) fn again_prompt(request: &str, moved: bool, access: Access) -> String {
    if is_agent_command(request) {
        return request.trim().to_string();
    }
    let (reset, usual) = if moved {
        ("", NOTHING_LOST[0])
    } else {
        (" It can be used again now.", NOTHING_LOST[1])
    };
    let on = access.goes_on(usual);
    format!("Your last turn was cut off because the account reached its usage limit.{reset} {on} The request was:\n\n{request}")
}

/// Words with which Claude Code ends a turn that its account's usage limit refused, when no event said so. Only these:
/// a bare "limit reached" is also how other programs and model servers say a request's rate or a conversation's
/// length was too much ("Rate limit reached for requests", "context length limit reached"), which is no rest of the
/// account. They are read only from Claude Code (`limit_in_words`).
const LIMIT_WORDS: [&str; 2] = ["hit your limit", "usage limit reached"];

/// What a program said about its account's limit in a turn.
#[derive(Debug, Clone, PartialEq)]
pub struct Limit {
    /// The window, as the program names it (`five_hour`, `seven_day`, ...), or empty.
    pub kind: String,
    /// When it resets, in Unix seconds, if the program said.
    pub until: Option<i64>,
}

/// An account's rest after a limit, as [`keep_rest`] kept it: until when, and after which window.
pub(super) struct Rest {
    account: String,
    until: i64,
    kind: String,
}

/// A `rate_limit_event` line of Claude Code: a limit when the account is refused and not on paid overage.
pub fn limit_of(v: &Value) -> Option<Limit> {
    let info = &v["rate_limit_info"];
    if info["status"] != "rejected" || info["isUsingOverage"] == true {
        return None;
    }
    Some(limit_named(info))
}

/// The limit a `rate_limit_info` of Claude Code speaks of, whether it is reached or not.
pub fn limit_named(info: &Value) -> Limit {
    // Seconds in what the program writes; a value in milliseconds is read as such.
    let until = info["resetsAt"]
        .as_f64()
        .map(|t| if t > 1e12 { t / 1000.0 } else { t } as i64);
    Limit {
        kind: info["rateLimitType"].as_str().unwrap_or("").to_string(),
        until,
    }
}

/// How used a limit of Antigravity CLI's plan must be for a `⚠` line to count as the account's usage limit.
const QUOTA_USED_PERCENT: f64 = 98.0;

/// Whether a turn of `kind` that ended with `stop` and whose last message is `text` should have its plan asked.
pub(super) fn checks_quota_line(kind: AgentKind, stop: &str, text: &str) -> bool {
    let line = text.trim();
    kind == AgentKind::Antigravity
        && stop == "end_turn"
        && line.starts_with('⚠')
        && !line.contains(['\n', '\r'])
        && line.chars().count() <= 300
}

/// The Unix time of a "Resets in 2h47m42s" note (days, hours, minutes, seconds, each may be missing), counted from `at`.
fn reset_in(text: &str, at: i64) -> Option<i64> {
    let low = text.to_lowercase();
    let start = low.find("resets in ")? + "resets in ".len();
    let mut s = low[start..].trim_start();
    let mut total: i64 = 0;
    let mut any = false;
    loop {
        let digits = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
        if digits == 0 {
            break;
        }
        let n: i64 = s[..digits].parse().ok()?;
        let rest = &s[digits..];
        let Some(unit) = rest.chars().next() else {
            break;
        };
        let after = &rest[unit.len_utf8()..];
        if after.starts_with(|c: char| c.is_ascii_alphabetic()) {
            break;
        }
        let secs: i64 = match unit {
            'd' => 86_400,
            'h' => 3_600,
            'm' => 60,
            's' => 1,
            _ => break,
        };
        total = total.saturating_add(n.saturating_mul(secs));
        any = true;
        s = after.trim_start();
    }
    any.then(|| at.saturating_add(total))
}

/// Whether Antigravity CLI's `⚠` line `text` (already checked by [`checks_quota_line`]) stopped the turn on the
/// account's usage limit, given the plan asked afresh (`plan`) and when the message came (`at`).
pub(super) fn antigravity_limit(
    text: &str,
    model: &str,
    plan: Option<&Value>,
    at: i64,
) -> Option<Limit> {
    // Only a fresh answer counts: one with `as_of` came from before a failed ask.
    let fresh = plan.filter(|u| u.get("as_of").is_none());
    let hit = fresh.and_then(|u| {
        kept_for_me::limits_of(u)
            .into_iter()
            .filter(|(_, of, used, resets)| {
                *used >= QUOTA_USED_PERCENT
                    && kept_for_me::draws(of, model)
                    && (*resets == 0 || *resets > at)
            })
            .max_by_key(|(_, _, used, resets)| (*resets > at, *resets, used.to_bits()))
    });
    if let Some((name, _, _, resets)) = hit {
        return Some(Limit {
            kind: name.to_string(),
            until: (resets > 0)
                .then_some(resets)
                .or_else(|| reset_in(text, at)),
        });
    }
    text.to_lowercase()
        .contains("quota reached")
        .then(|| Limit {
            kind: String::new(),
            until: reset_in(text, at),
        })
}

/// A failed turn's last words that say the account's limit refused it. Only Claude Code's words are known: another
/// kind of agent saying something like them is not taken for its account's usage limit.
pub fn limit_in_words(kind: AgentKind, text: &str) -> bool {
    let low = text.to_lowercase();
    kind == AgentKind::Claude && LIMIT_WORDS.iter().any(|w| low.contains(w))
}

/// The time an account rests until: what the program said, kept between 5 seconds and `MOST_REST_SECS` from now.
pub fn rest_until(limit: &Limit, now: i64) -> i64 {
    limit
        .until
        .unwrap_or(now + UNKNOWN_REST_SECS)
        .clamp(now + 5, now + MOST_REST_SECS)
}

/// Keep that an account rests until `until`, after a limit of the window `kind`: an account that rests until later
/// already (a seven-day window, while a turn that gave no time asks for an hour) keeps the later rest and its window.
/// Returns until when, and after which window, it rests now.
pub fn keep_rest(
    c: &Connection,
    account: &str,
    until: i64,
    kind: &str,
    now: i64,
) -> Result<(i64, String), String> {
    db::exec(
        c,
        "INSERT INTO account_rest (account, until, kind, since) VALUES (?1, ?2, ?3, ?4) \
         ON CONFLICT (account) DO UPDATE SET \
           kind = CASE WHEN excluded.until > account_rest.until THEN excluded.kind ELSE account_rest.kind END, \
           since = CASE WHEN excluded.until > account_rest.until THEN excluded.since ELSE account_rest.since END, \
           until = MAX(account_rest.until, excluded.until)",
        params![account, until, kind, now],
    )?;
    let row = db::one(
        c,
        "SELECT until, kind FROM account_rest WHERE account = ?1",
        params![account],
    )?
    .unwrap_or(Value::Null);
    Ok((
        row["until"].as_i64().unwrap_or(until),
        row["kind"].as_str().unwrap_or(kind).to_string(),
    ))
}

/// A time as the person reads it, in this machine's time zone.
pub fn when(ts: i64) -> String {
    crate::budgets::zone(None)
        .map(|tz| crate::budgets::shown(ts, &tz))
        .unwrap_or_else(|_| ts.to_string())
}

impl Engine {
    /// Until when an account rests, if it does now.
    pub(super) fn resting(&self, account: &str) -> Option<(i64, String)> {
        let now = crate::clock::clock();
        self.db(|c| {
            db::rows(
                c,
                "SELECT until, kind FROM account_rest WHERE account = ?1 AND until > ?2",
                params![account, now],
            )
        })
        .ok()?
        .first()
        .map(|r| {
            (
                r["until"].as_i64().unwrap_or(0),
                r["kind"].as_str().unwrap_or("").to_string(),
            )
        })
    }

    /// When what waits in the line for an account goes: its reset with the margin after it, if that is not over.
    pub(super) fn goes_after_rest(&self, account: &str) -> Option<i64> {
        let now = crate::clock::clock();
        let sql = "SELECT until + ?3 AS at FROM account_rest WHERE account = ?1 AND at > ?2";
        self.db(|c| db::one(c, sql, params![account, now, AFTER_RESET_SECS]))
            .ok()
            .flatten()?["at"]
            .as_i64()
    }

    /// Whether an account's rest has ended less than `AFTER_RESET_SECS` ago.
    pub(in crate::engine) fn just_reset(&self, account: &str, now: i64) -> bool {
        self.db(|c| {
            db::rows(
                c,
                "SELECT 1 FROM account_rest WHERE account = ?1 AND until <= ?2 AND until + ?3 > ?2",
                params![account, now, AFTER_RESET_SECS],
            )
        })
        .is_ok_and(|r| !r.is_empty())
    }

    /// Where an item whose account rests goes on, by `agent.fallback`: the next account of the list after its own
    /// (going round) that can run a turn and that the settings offer for the item's project, or a quick chat's organization. None when its account
    /// does not rest and its model server is not off, is not in the list, or no other account can take it. Nor for a side
    /// question, which runs as its task does or not at all.
    pub(super) fn fallback_to(&self, task_id: i64) -> Option<Moved> {
        if self.is_side(task_id) {
            return None;
        }
        let from = self.agent_id(task_id);
        let until = self.resting(&from).map(|(until, _)| until);
        if until.is_none() && !self.waits_for_server(task_id, &from) {
            return None;
        }
        let to = self.fallback_from(&from, task_id)?;
        Some(Moved {
            from,
            to,
            until,
            ..Moved::default()
        })
    }

    /// Whether an account can run a turn now: it does not rest after its usage limit, and its model server is not off.
    pub(super) fn can_run(&self, account: &str) -> bool {
        self.resting(account).is_none() && !self.server_off(account)
    }

    /// The account of `agent.fallback` that takes over the item from the account `from`, which can run nothing now.
    /// Where it is the model server of `from` that is off, only an account on a model server of the person's own does:
    /// the list says where work goes on at a usage limit, which such a server has none of, so nothing in it says that
    /// the work may leave the person's own servers, or cost anything.
    pub(super) fn fallback_from(&self, from: &str, task_id: i64) -> Option<String> {
        let rests = self.resting(from).is_some();
        let can = |a: &str| self.can_run(a) && (rests || self.own_server(a).is_some());
        self.fallbacks(from, task_id, can)?.into_iter().next()
    }

    /// The accounts of `agent.fallback` after `from`, going round, that the settings offer for the item and that `can`.
    pub(super) fn fallbacks(
        &self,
        from: &str,
        task_id: i64,
        can: impl Fn(&str) -> bool,
    ) -> Option<Vec<String>> {
        // An attempt waits for its own account: the person compares what each of them made.
        if self.is_unkept_attempt(task_id) {
            return None;
        }
        let task = self.task(task_id).ok()?;
        let project = self.project(task.project_id).ok()?;
        let offered = |a: &str| {
            self.agent_of_kind(project.folder(), a).is_some() && self.chat_may_use(&task, a).is_ok()
        };
        let order = self.agents().fallback.clone();
        let at = order.iter().position(|a| a == from)?;
        let others = order[at + 1..].iter().chain(order[..at].iter());
        Some(others.filter(|a| can(a) && offered(a)).cloned().collect())
    }

    /// The account whose reset a turn of the task waits for that would run on `own`, and when it goes then: the first of all
    /// that may take it for `any`, else its own. None where one of them is free.
    pub(super) fn first_reset(&self, task: i64, own: String, any: bool) -> Option<(String, i64)> {
        let others = self.fallbacks(&own, task, |a| !self.server_off(a));
        let at = self.goes_after_rest(&own)?;
        let mut first = (own, at);
        for other in others.unwrap_or_default() {
            let at = self.goes_after_rest(&other)?;
            if any && at < first.1 {
                first = (other, at);
            }
        }
        Some(first)
    }

    /// Before a turn: an item whose account rests moves to the account `fallback_to` named, in a new conversation
    /// in the same work. Only the item's row and its conversation change here, which the turn's start gives back as
    /// they were when no turn starts after all (`agent_back`); the move is said (`fallback_said`) once the turn is
    /// there. The agent the item was made to run as (`own_agent`) stays the one the person chose: nobody chose this
    /// account for it, and `put_step_agent` keeps the item on it. Returns whether it is another agent program.
    pub(super) fn fall_back(&self, task_id: i64, to: &str) -> R<bool> {
        let row = self.row("tasks", task_id)?;
        let project = self.project(row["project_id"].as_i64().unwrap_or(0))?;
        let agent = self
            .agent_of_kind(project.folder(), to)
            .ok_or_else(|| no(409, format!("the account {to} is not offered here")))?;
        let to = who_runs::RunsAs::of(to, &agent);
        self.run_task_as(&row, &to, (true, false), None)
    }

    /// What the agent of an item that moved to another account is told first.
    pub(super) fn fallback_told(moved: &Moved) -> String {
        let (from, to) = (&moved.from, &moved.to);
        let why = match (&moved.kept, moved.until) {
            (Some(k), _) => &format!(
                "whose last {}% the person keeps for themselves and whose “{}” is {}% used",
                k.keep, k.limit, k.used
            ),
            (_, Some(_)) => "which reached its usage limit",
            (_, None) => "whose model server doesn't answer",
        };
        let which = if moved.back { "your earlier" } else { "a new" };
        format!(
            "This item was moved from the account {from}, {why}, to {to}. The conversation so far stayed with {from}: this is {which} one, in the same work. Look at what is there before you go on."
        )
    }

    /// The move of an item to another account (`fall_back`), said once its turn has begun: in the record
    /// (`task.account_fallback`, which says that the account rests, or `task.runs_as`) and on the item.
    pub(super) fn fallback_said(&self, task_id: i64, sid: i64, moved: &Moved, other_kind: bool) {
        let (from, to, until) = (&moved.from, &moved.to, moved.until);
        let action = if moved.kept.is_some() {
            "task.runs_as"
        } else {
            "task.account_fallback"
        };
        let detail = match &moved.kept {
            Some(k) => {
                json!({"from": from, "to": to, "session": sid, "model_reset": other_kind, "why": "kept for the person",
                    "limit": k.limit, "used_percent": k.used, "kept_percent": k.keep})
            }
            None => {
                json!({"from": from, "to": to, "from_rests_until": until, "session": sid, "model_reset": other_kind})
            }
        };
        self.note(task_id, "workroom", action, detail);
        let which = if moved.back { "its earlier" } else { "a new" };
        let reset = if other_kind {
            " It is another kind of agent, so the item's model and thinking level are its own defaults."
        } else {
            ""
        };
        self.emit(
            task_id,
            sid,
            "note",
            json!({"text": format!("{}, so this item goes on as {} (agent.fallback), in {which} conversation in the same work.{reset}",
                    match (&moved.kept, until) {
                        (Some(kept), _) => format!("You {}", kept.past(&self.account_name(from))),
                        (_, Some(until)) => format!("The account {} rests until {} after its usage limit", self.account_name(from), when(until)),
                        (_, None) => format!("The model server of {} doesn't answer", self.account_name(from)),
                    },
                    self.account_name(to)),
                "fallback": {"from": from, "to": to}}),
        );
    }

    /// The session's turn was cut by its account's usage limit and starts again after the reset.
    pub(super) fn waits_for_reset(&self, sid: i64) -> bool {
        self.db(|c| {
            db::rows(
                c,
                "SELECT 1 FROM resume_after_limit WHERE session_id = ?1",
                params![sid],
            )
        })
        .is_ok_and(|r| !r.is_empty())
    }

    /// The session's turn was cut by a restart of Workroom and goes on by itself (`recover.rs`).
    pub(super) fn goes_on_after_restart(&self, sid: i64) -> bool {
        self.db(|c| {
            db::rows(
                c,
                "SELECT 1 FROM resume_after_limit WHERE session_id = ?1 AND why = 'restart'",
                params![sid],
            )
        })
        .is_ok_and(|r| !r.is_empty())
    }

    /// A turn starts on the item: no cut turn of it starts again later.
    pub(super) fn drop_resume(&self, task_id: i64) {
        let _ = self.db(|c| {
            db::exec(
                c,
                "DELETE FROM resume_after_limit WHERE task_id = ?1",
                params![task_id],
            )
        });
    }

    /// Whether a cut turn `by` the person, or of another that is no step, is to go behind the start of a step that the workflow
    /// is about to make.
    fn step_starts_first(&self, task_id: i64, by: &Value) -> bool {
        let steps = by.as_str().unwrap_or("").starts_with("workflow:");
        !steps && lock(&self.flowing).contains(&task_id)
    }

    /// The task's cut turn is not to start again any more: its outcome stops saying that it goes on by itself. Nothing
    /// changes when another turn has begun since, when the last one's outcome does not say so, or while a start is kept
    /// still: a turn of the step waits behind what Workroom asks for in between (`writer.rs`).
    pub(super) fn does_not_go_on(&self, task_id: i64) {
        let _ = self.db(|c| {
            db::exec(
                c,
                "UPDATE turns SET outcome = replace(outcome, ?2, ?3) WHERE state = 'interrupted' AND id = \
                 (SELECT MAX(u.id) FROM turns u JOIN sessions s ON s.id = u.session_id \
                  WHERE s.task_id = ?1 AND s.role = 'author') \
                 AND NOT EXISTS (SELECT 1 FROM resume_after_limit WHERE task_id = ?1)",
                params![task_id, GOES_ON, DID_NOT_GO_ON],
            )
        });
    }

    /// Before a turn starts: an account that rests refuses it, with until when.
    pub(super) fn rest_gate(&self, task_id: i64, account: &str) -> R<()> {
        let Some((until, kind)) = self.resting(account) else {
            return Ok(());
        };
        let window = if kind.is_empty() {
            String::new()
        } else {
            format!(" ({kind})")
        };
        let text = format!(
            "the account {} reached its usage limit{window} and rests until {}. Start this again after that, or give the item another account",
            self.account_name(account),
            when(until)
        );
        self.emit(
            task_id,
            0,
            "note",
            json!({"text": format!("Not started: {text}."), "error": true, "rest": {"account": account, "until": until}}),
        );
        Err(no(409, text))
    }

    /// Keep that an account rests until `until` after its limit cut a turn, if the account has not changed sign-in
    /// since `void`. The time is worked out once, before the first try, so that a save that comes late makes no rest longer.
    pub(super) fn rest_from(&self, account: String, limit: &Limit, void: u64) -> Option<Rest> {
        let now = now();
        let said = rest_until(limit, crate::clock::clock());
        // A rest that lasts longer already is kept: the turn starts again when the account is free.
        let kept = std::cell::RefCell::new((said, limit.kind.clone()));
        let saved = self.save_while(
            &format!("until when the account {account} rests"),
            |go| self.with_rest_void(&account, void, go),
            |c| {
                *kept.borrow_mut() = keep_rest(c, &account, said, &limit.kind, now)?;
                Ok(())
            },
        );
        if !saved {
            return None;
        }
        let (until, kind) = kept.into_inner();
        Some(Rest {
            account,
            until,
            kind,
        })
    }

    /// Move forward cut turns that waited on a rest which `plan_void` just cleared.
    pub(super) fn resume_after_void(&self) {
        let now = crate::clock::clock();
        let Ok(rows) = self.db(|c| {
            let sql = "SELECT session_id, task_id, at, tries, extra FROM resume_after_limit WHERE at > ?1";
            db::rows(c, sql, params![now])
        }) else {
            return;
        };
        for r in rows {
            let (task_id, at) = (
                r["task_id"].as_i64().unwrap_or(0),
                r["at"].as_i64().unwrap_or(0),
            );
            let retry = r["tries"].as_i64().unwrap_or(0) > 0 && at <= now + RETRY_SECS;
            let kept = composer::Extra::whole_in(&r);
            if retry
                || self.would_rest(task_id, &kept).is_some()
                || self.just_reset(&self.agent_id(task_id), now)
            {
                continue;
            }
            let sid = r["session_id"].as_i64().unwrap_or(0);
            let sql = "UPDATE resume_after_limit SET at = ?1 WHERE session_id = ?2 AND at > ?1";
            self.save_once("moving a cut turn forward after a new sign-in", |c| {
                db::exec(c, sql, params![now, sid]).map(|_| ())
            });
        }
    }

    /// A turn failed on its account's limit: the account rests (`rest`, as [`Engine::rest_from`] kept it), and the turn
    /// is started again once the limit has reset, or at once when `rest` is `None` (the account's sign-in changed).
    /// Returns what the item is told, and whether the turn is to start again. `whole` as for [`Engine::after_limit_of`].
    pub(super) fn rest_after(
        &self,
        ctx: &TurnCtx,
        limit: &Limit,
        rest: Option<&Rest>,
        whole: Option<&cut_before::Whole>,
    ) -> (String, bool) {
        let (task_id, sid) = (ctx.task_id, ctx.sid);
        let now = now();
        // Started again once already: not again, and the request is what was asked first, never the words that
        // started it again around it. A side question is asked again by the person, or not at all.
        let side = self.is_side(task_id);
        let again = !side && ctx.extra.after_limit.is_none();
        let prepared = again.then(|| {
            let request = asked(ctx);
            let (chain, hop) = self.chain_of(ctx.turn_id);
            let (prompt, extra) = match whole {
                Some(whole) => (ctx.prompt.clone(), whole.extra.to_string()),
                None => (
                    again_prompt(request, false, ctx.access),
                    ctx.extra.stored_ask(),
                ),
            };
            let extra = self.with_the_steps_behind(task_id, extra);
            (request, chain, hop, prompt, extra)
        });
        let insert_resume = |tx: &Connection, at: i64| -> Result<(), String> {
            let Some((request, chain, hop, prompt, extra)) = &prepared else {
                return Ok(());
            };
            if let Some(whole) = whole {
                whole.messages_wait_in(tx)?;
            }
            db::exec(
                tx,
                "INSERT OR REPLACE INTO resume_after_limit (session_id, task_id, at, since, prompt, request, by, principal, chain, hop, tries, cut_turn, extra, person_id) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, 0, ?11, ?12, ?13)",
                params![sid, task_id, at, now, prompt, request, ctx.by,
                    ctx.principal.clone().unwrap_or_default(), chain, hop, ctx.turn_id, extra, ctx.person],
            )
            .map(|_| ())
        };
        let current = rest.filter(|r| {
            if again {
                self.save_while(
                    "keeping a cut turn for after the limit",
                    |go| self.with_rest_void(&r.account, ctx.plan_void, go),
                    |tx| insert_resume(tx, r.until + AFTER_RESET_SECS),
                )
            } else {
                self.rest_void(&r.account) == ctx.plan_void
            }
        });
        let Some(rest) = current else {
            if again {
                self.save("keeping a cut turn after a sign-in change", |tx| {
                    insert_resume(tx, crate::clock::clock())
                });
                let told = "The account was removed or got another sign-in while this turn ran: Workroom starts this turn again by itself.";
                return (told.into(), true);
            }
            return (
                "This turn reached the usage limit of an earlier sign-in.".into(),
                false,
            );
        };
        let (account, until, kind) = (rest.account.as_str(), rest.until, rest.kind.as_str());
        self.note(
            task_id,
            "workroom",
            "account.rest",
            json!({"account": account, "kind": kind, "until": until, "said_until": limit.until, "session": sid,
                "starts_again": again}),
        );
        let told = self.rest_told(task_id, rest, side, again);
        (told, again)
    }

    fn rest_told(&self, task_id: i64, rest: &Rest, side: bool, again: bool) -> String {
        let (account, until, kind) = (rest.account.as_str(), rest.until, rest.kind.as_str());
        let window = if kind.is_empty() {
            String::new()
        } else {
            format!(" ({kind})")
        };
        if side {
            format!(
                "The account {} reached its usage limit{window}. It rests until {}. Ask again after that.",
                self.account_name(account),
                when(until)
            )
        } else if again {
            // An attempt takes neither a message nor another account before it is kept (`attempts.rs`).
            let meanwhile = if self.is_unkept_attempt(task_id) {
                ""
            } else {
                " A message you send meanwhile waits for the reset and goes after it; to go on sooner, give the item another account."
            };
            format!(
                "The account {} reached its usage limit{window}. It rests until {}, and Workroom starts this turn again by itself then.{meanwhile}",
                self.account_name(account),
                when(until)
            )
        } else {
            format!(
                "The account {} reached its usage limit{window} again, in the turn Workroom started again after it. It rests until {}, and Workroom does not start this turn a third time: send a message to go on (it waits for the reset and goes after it), or give the item another account.",
                self.account_name(account),
                when(until)
            )
        }
    }

    /// The chain of messages between agents a turn is on, and how far along: (0, 0) when none.
    pub(super) fn chain_of(&self, turn_id: i64) -> (i64, i64) {
        self.db(|c| {
            db::one(
                c,
                "SELECT chain, hop FROM message_turns WHERE turn_id = ?1",
                params![turn_id],
            )
        })
        .ok()
        .flatten()
        .map_or((0, 0), |r| {
            (
                r["chain"].as_i64().unwrap_or(0),
                r["hop"].as_i64().unwrap_or(0),
            )
        })
    }

    /// What goes with the start again of a turn its account's usage limit cut, made at once on another account.
    /// `whole`: what that turn was started with, where its agent had not begun.
    pub(super) fn after_limit_of(
        &self,
        ctx: &TurnCtx,
        whole: Option<&cut_before::Whole>,
    ) -> composer::Extra {
        let (chain, hop) = self.chain_of(ctx.turn_id);
        let row = whole.map(|w| json!({"extra": w.extra.to_string()}));
        composer::Extra {
            after_limit: Some(AfterLimit { chain, hop }),
            request: asked(ctx).to_string(),
            heard: ctx.extra.heard.clone(),
            ..composer::Extra::whole_in(&row.unwrap_or_default())
        }
    }

    /// A start again of a cut turn is on the cut turn's chain of messages, as a turn given a message is.
    pub(super) fn resume_chain(&self, turn_id: i64, chain: i64, hop: i64) {
        let _ = self.db(|c| {
            db::exec(
                c,
                "INSERT INTO message_turns (turn_id, chain, hop) VALUES (?1, ?2, ?3) \
                 ON CONFLICT (turn_id) DO UPDATE SET chain = excluded.chain, hop = excluded.hop \
                 WHERE excluded.hop >= message_turns.hop",
                params![turn_id, chain, hop],
            )
        });
    }

    /// Why the last start of the task's kept turn was refused: `resume_tick` leaves it in the note that says so.
    pub(super) fn start_refused(&self, task_id: i64, since: Option<i64>) -> String {
        self.last_noted(task_id, since, "$.start_refused")
    }

    /// What the last note of the task that has `key` in its data keeps there, since its kept turn waits.
    pub(super) fn last_noted(&self, task_id: i64, since: Option<i64>, key: &str) -> String {
        self.db(|c| {
            db::one(
                c,
                "SELECT json_extract(data, ?3) AS why FROM events WHERE task_id = ?1 AND kind = 'note' \
                 AND ts >= ?2 AND json_valid(data) AND json_extract(data, ?3) IS NOT NULL \
                 ORDER BY id DESC LIMIT 1",
                params![task_id, since.unwrap_or(0), key],
            )
        })
        .ok()
        .flatten()
        .and_then(|r| r["why"].as_str().map(str::to_string))
        .unwrap_or_default()
    }

    /// Start again each turn that its account's limit cut, once the limit has reset. A session a person has gone on
    /// with meanwhile (a turn started since, or one running), or whose item is finished, is left as it is, and its
    /// row goes. One whose account rests again (another turn's limit moved the reset later) waits for that reset;
    /// one whose start is refused otherwise (a budget) is tried again later, a few times. The row goes
    /// when the turn has begun (`begin_turn_with`). So does a turn that was held back while Workroom waited to restart
    /// (`held`, `restart.rs`): it never ran, and starts with everything it was to be started with.
    ///
    /// While "Before you start" is not accepted nothing is tried and nothing given up: an update may ask for it in the
    /// night, and all of it goes on at the first look after the person accepted.
    ///
    /// A task that says that it works is left to the next look: a row is written while its cut turn is settled, which may be
    /// over by the time the row is looked at, and it would seem to be of a task that has gone on.
    ///
    /// Returns those that did not start and that are to be told of: whoever calls has that said (`say_not_started`).
    pub(super) fn resume_tick(self: &Arc<Self>, now: i64) -> NotStarted {
        let not_started = Mutex::new(NotStarted::default());
        // Workroom waits to restart: all of it waits for that.
        if self.starts_no_turns() {
            return NotStarted::default();
        }
        // A rest is kept for the margin after its reset too, so that what waited for it goes only then.
        let _ = self.db(|c| {
            db::exec(
                c,
                "DELETE FROM account_rest WHERE until + ?2 <= ?1",
                params![now, AFTER_RESET_SECS],
            )
        });
        if self.require_consent().is_err() {
            return NotStarted::default();
        }
        let Ok(due) = self.db(|c| {
            db::rows(
                c,
                "SELECT r.session_id, r.task_id, r.at, r.prompt, r.request, r.by, r.principal, r.chain, r.hop, r.tries, r.why,
                   r.held, r.extra, r.person_id, r.cut_turn, r.since AS began, t.state AS task_state,
                   (SELECT COUNT(*) FROM turns u JOIN sessions s ON s.id = u.session_id
                     WHERE s.task_id = r.task_id AND u.started_ts >= r.since AND u.id > r.cut_turn) AS since
                 FROM resume_after_limit r JOIN tasks t ON t.id = r.task_id WHERE r.at <= ?1 AND t.state != 'working'
                 ORDER BY r.held, r.since, r.rowid",
                params![now],
            )
        }) else {
            return NotStarted::default();
        };
        // Side by side, so that a small one does not wait for a large one's files to be copied; the last is waited for,
        // since the messages below go after the cut turns.
        starting::side_by_side(due, |r| {
            let sid = r["session_id"].as_i64().unwrap_or(0);
            let task_id = r["task_id"].as_i64().unwrap_or(0);
            // Its row is written while the last of the cut turn is settled (`recover.rs`): the next look takes it.
            if self.bringing_back(task_id) {
                return;
            }
            let drop_row = || {
                let _ = self.db(|c| {
                    db::exec(
                        c,
                        "DELETE FROM resume_after_limit WHERE session_id = ?1",
                        params![sid],
                    )
                });
            };
            // What Workroom asked for meanwhile runs, or waits for room: the cut turn goes after it.
            if self.asks_now(task_id) || self.step_starts_first(task_id, &r["by"]) {
                return;
            }
            let state = r["task_state"].as_str().unwrap_or("");
            let gone_on = r["since"].as_i64().unwrap_or(0) > 0;
            // A held turn may be its task's first.
            let held = r["held"] == 1;
            let waits =
                state == TaskState::Idle.as_str() || held && state == TaskState::New.as_str();
            if !waits
                || gone_on
                || self.in_line(task_id)
                || lock(&self.live)
                    .get(&sid)
                    .is_some_and(|l| lock(&l.turn).is_some())
            {
                drop_row();
                if !waits {
                    self.does_not_go_on(task_id);
                }
                return;
            }
            // The account rests again, until later: the turn waits for that reset, unless `agent.fallback` moves it.
            let kept = composer::Extra::whole_in(&r);
            if let Some((_, until)) = self.would_rest(task_id, &kept) {
                let _ = self.db(|c| {
                    db::exec(
                        c,
                        "UPDATE resume_after_limit SET at = ?1 WHERE session_id = ?2",
                        params![until + AFTER_RESET_SECS, sid],
                    )
                });
                // The time before it tells what was said already, also after a restart: a few seconds more are no news.
                let at = until + AFTER_RESET_SECS;
                if at > r["at"].as_i64().unwrap_or(0).max(now) + WORTH_SAYING_SECS {
                    lock(&not_started).later.push((task_id, sid, at));
                }
                return;
            }
            let text = |k: &str| r[k].as_str().unwrap_or("").to_string();
            let restart = r["why"] == "restart";
            let request = text("request");
            // As it was written when the turn was cut (`rest_after`, `recover.rs`): what became of its work is said by
            // what that turn was, whatever the item's step is now.
            let prompt = text("prompt");
            // One cut on purpose, for an update, is told so: the start side cannot tell it from a crash.
            let whole = kept.whole;
            let prompt = if restart && !held && !whole {
                let why = self.cut_why(r["cut_turn"].as_i64().unwrap_or(0));
                super::restart::told_cut_on_purpose(&why, &request, prompt)
            } else {
                prompt
            };
            let by = match text("by") {
                by if by.is_empty() => "workroom".to_string(),
                by => by,
            };
            let cut = AfterLimit {
                chain: r["chain"].as_i64().unwrap_or(0),
                hop: r["hop"].as_i64().unwrap_or(0),
            };
            let asks = kept.ask != writer::Ask::Nothing;
            let extra = composer::Extra {
                after_limit: (!restart).then(|| cut.clone()),
                after_restart: restart.then_some(cut),
                // One a restart cut was under way before all that wait in line for room; a held one never began.
                front: restart && !held,
                request: request.clone(),
                has_row: true,
                ..kept
            };
            let start = || self.begin_turn_with(sid, &prompt, &by, extra);
            let principal = text("principal");
            let started = people::by(people::of(&r), || match principal.as_str() {
                "" => start(),
                p => acting::with_principal(p, start),
            });
            match started {
                // It waits in line for room, which the task says, and goes on from there.
                Ok(turn_line::IN_LINE) => {}
                // Another restart was asked for between the look above and here: the turn is held for that one.
                Ok(super::restart::HELD) => {}
                Ok(turn) => {
                    self.asked_again_in(task_id, turn);
                    let said = if held {
                        "Workroom started the turn it had kept while it waited to restart."
                    } else if restart && whole {
                        "Workroom has started again, and so has the turn that its agent had not begun, with everything it was asked."
                    } else if restart {
                        "Workroom has started again: the agent goes on with the turn the restart cut."
                    } else {
                        "The account can be used again: Workroom started the cut turn again."
                    };
                    self.tell(task_id, sid, said);
                }
                Err(e) => {
                    let tries = r["tries"].as_i64().unwrap_or(0) + 1;
                    if tries >= MOST_TRIES {
                        // One of the step's that waited behind it goes on.
                        if asks {
                            self.ask_taken_up(task_id);
                        } else {
                            drop_row();
                        }
                        self.does_not_go_on(task_id);
                        lock(&not_started).given_up.push(GivenUp {
                            task_id,
                            sid,
                            cut_turn: r["cut_turn"].as_i64().unwrap_or(0),
                            since: why_again(restart),
                            why: e.text,
                        });
                    } else {
                        let _ = self.db(|c| {
                            db::exec(
                                c,
                                "UPDATE resume_after_limit SET at = ?1, tries = ?2 WHERE session_id = ?3",
                                params![now + RETRY_SECS, tries, sid],
                            )
                        });
                        // Said once: the tries after it say nothing more until the last, unless another reason
                        // refuses it. `start_refused` keeps the reason, for where the task says why it waits.
                        if tries == 1 || self.start_refused(task_id, r["began"].as_i64()) != e.text
                        {
                            let text = format!("{}, but the cut turn could not start again: {}. Workroom tries again every {} minutes, {} times more, or send a message to go on.", why_again(restart), e.text, RETRY_SECS / 60, MOST_TRIES - tries);
                            self.emit(
                                task_id,
                                sid,
                                "note",
                                json!({"text": text, "error": true, "start_refused": e.text}),
                            );
                        }
                    }
                }
            }
        });
        crate::test_hooks::wait(test_hook!("WORKROOM_TEST_CUT_LOOKED_HOLD"));
        // Messages that waited for a reset: each item's first goes now, as after a turn, once the margin after the
        // reset has passed, as the cut turn does (an account whose rest has ended is free again for anything else).
        let waiting = self
            .db(|c| db::rows(c, "SELECT DISTINCT task_id FROM queued", params![]))
            .unwrap_or_default();
        starting::side_by_side(waiting, |w| {
            let task_id = w["task_id"].as_i64().unwrap_or(0);
            if !self.just_reset(&self.agent_id(task_id), now) {
                self.send_queued(task_id);
            }
        });
        not_started.into_inner().unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_command_of_the_agents_own_goes_again_bare_and_words_go_again_with_their_note() {
        let writes = Access::Writes;
        assert_eq!(again_prompt("/compact", false, writes), "/compact");
        assert_eq!(
            again_prompt("  /compact keep the plan\n", true, writes),
            "/compact keep the plan"
        );
        assert_eq!(
            super::super::recover::restart_prompt("/compact", writes, true),
            "/compact"
        );
        assert!(again_prompt("/srv/notes.md is wrong", false, writes)
            .starts_with("Your last turn was cut off"));
        assert!(
            super::super::recover::restart_prompt("fix it", writes, true)
                .starts_with("Workroom was restarted")
        );
        assert!(
            is_agent_command("/skill:review now")
                && !is_agent_command("/")
                && !is_agent_command("// a comment")
        );
    }

    #[test]
    fn a_refused_account_is_a_limit_and_an_allowed_one_or_overage_is_not() {
        let ev = |s: &str| serde_json::from_str::<Value>(s).unwrap();
        assert_eq!(
            limit_of(&ev(
                r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":1790578200,"rateLimitType":"five_hour"}}"#
            )),
            Some(Limit {
                kind: "five_hour".into(),
                until: Some(1790578200)
            })
        );
        assert_eq!(
            limit_of(&ev(r#"{"rate_limit_info":{"status":"rejected","resetsAt":1790578200000,"rateLimitType":"seven_day"}}"#))
                .and_then(|l| l.until),
            Some(1790578200)
        );
        assert_eq!(
            limit_of(&ev(r#"{"rate_limit_info":{"status":"rejected"}}"#)),
            Some(Limit {
                kind: String::new(),
                until: None
            })
        );
        for s in [
            r#"{"rate_limit_info":{"status":"allowed","resetsAt":1790578200}}"#,
            r#"{"rate_limit_info":{"status":"allowed_warning","resetsAt":1790578200}}"#,
            r#"{"rate_limit_info":{"status":"rejected","isUsingOverage":true}}"#,
        ] {
            assert_eq!(limit_of(&ev(s)), None, "{s}");
        }
    }

    #[test]
    fn a_shorter_rest_does_not_shorten_a_longer_one() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(db::SCHEMA).unwrap();
        let week = 1_000_000 + 5 * 24 * 3600;
        assert_eq!(
            keep_rest(&c, "claude", week, "seven_day", 1_000_000).unwrap(),
            (week, "seven_day".to_string())
        );
        // A later turn's limit that gave no time asks for an hour: the five days stay, with their window.
        assert_eq!(
            keep_rest(&c, "claude", 1_000_100 + UNKNOWN_REST_SECS, "", 1_000_100).unwrap(),
            (week, "seven_day".to_string())
        );
        // A rest that lasts longer still takes its place, with its own window.
        assert_eq!(
            keep_rest(&c, "claude", week + 60, "five_hour", 1_000_200).unwrap(),
            (week + 60, "five_hour".to_string())
        );
        // Each account rests on its own.
        assert_eq!(
            keep_rest(&c, "b", 1_000_300, "", 1_000_200).unwrap(),
            (1_000_300, String::new())
        );
    }

    #[test]
    fn a_rest_is_kept_between_five_seconds_and_eight_days() {
        let now = 1_000_000;
        let at = |until| {
            rest_until(
                &Limit {
                    kind: String::new(),
                    until,
                },
                now,
            )
        };
        assert_eq!(at(Some(now + 600)), now + 600);
        assert_eq!(at(None), now + UNKNOWN_REST_SECS);
        assert_eq!(at(Some(now - 5)), now + 5);
        assert_eq!(at(Some(now + 90 * 24 * 3600)), now + MOST_REST_SECS);
    }

    #[test]
    fn the_programs_words_for_a_limit_are_known() {
        let claude = AgentKind::Claude;
        assert!(limit_in_words(
            claude,
            "You've hit your limit · resets 3pm (America/Chicago)"
        ));
        assert!(limit_in_words(
            claude,
            "Claude AI usage limit reached|1790578200"
        ));
        assert!(!limit_in_words(claude, "API Error: 500 internal"));
    }

    #[test]
    fn a_requests_rate_or_a_conversations_length_is_no_rest_of_the_account() {
        for text in [
            "API Error: 429 Rate limit reached for requests",
            "Error: context length limit reached",
            "Rate limit reached for gpt-5 in organization org-x on tokens per min",
        ] {
            assert!(!limit_in_words(AgentKind::Claude, text), "{text}");
        }
        // Only Claude Code's own words are read: another program saying them is not its account's limit.
        for kind in [
            AgentKind::Copilot,
            AgentKind::Antigravity,
            AgentKind::Hermes,
            AgentKind::Pi,
            AgentKind::Acp,
        ] {
            assert!(!limit_in_words(kind, "You've hit your limit"), "{kind:?}");
            assert!(!limit_in_words(kind, "usage limit reached"), "{kind:?}");
        }
    }

    #[test]
    fn antigravity_quota_lines_and_reset_times_are_read() {
        let now = 1_800_000_000;
        let line = "\n⚠ Individual quota reached. Please upgrade your subscription to increase your limits. Resets in 2h47m42s.\n";
        assert!(checks_quota_line(AgentKind::Antigravity, "end_turn", line));
        assert_eq!(
            antigravity_limit(line, "gemini-3-pro", None, now),
            Some(Limit {
                kind: String::new(),
                until: Some(now + 2 * 3600 + 47 * 60 + 42),
            })
        );
        let two = "⚠ Individual quota reached. Please upgrade your subscription to increase your limits. Resets in 2h47m40s.";
        assert_eq!(
            antigravity_limit(two, "gemini-3-pro", None, now),
            Some(Limit {
                kind: String::new(),
                until: Some(now + 2 * 3600 + 47 * 60 + 40),
            })
        );
        let three = "⚠ Individual quota reached. Please upgrade your subscription to increase your limits. Resets in 1h58m1s.";
        assert_eq!(
            antigravity_limit(three, "gemini-3-pro", None, now),
            Some(Limit {
                kind: String::new(),
                until: Some(now + 3600 + 58 * 60 + 1),
            })
        );
        assert_eq!(
            antigravity_limit(
                "⚠ Model quota reached. Resets in 1h58m1s.",
                "gemini-3-pro",
                None,
                now
            ),
            Some(Limit {
                kind: String::new(),
                until: Some(now + 3600 + 58 * 60 + 1),
            })
        );
        assert_eq!(
            antigravity_limit("⚠ third-party quota reached.", "gemini-3-pro", None, now),
            Some(Limit {
                kind: String::new(),
                until: None,
            })
        );
        assert_eq!(
            antigravity_limit("⚠ Individual quota reached. Resets in 6d2h.", "", None, now),
            Some(Limit {
                kind: String::new(),
                until: Some(now + 6 * 86_400 + 2 * 3600),
            })
        );
        // Ordinary answers never trigger the plan check.
        assert!(!checks_quota_line(
            AgentKind::Antigravity,
            "end_turn",
            "In my review I saw the string quota reached."
        ));
        assert!(!checks_quota_line(
            AgentKind::Antigravity,
            "end_turn",
            &format!("⚠ {}", "x".repeat(300))
        ));
        assert!(!checks_quota_line(
            AgentKind::Antigravity,
            "end_turn",
            "⚠ first line\nsecond line"
        ));
        assert!(!checks_quota_line(
            AgentKind::Antigravity,
            "max_tokens",
            line
        ));
        for kind in [
            AgentKind::Claude,
            AgentKind::Copilot,
            AgentKind::Hermes,
            AgentKind::Pi,
            AgentKind::Acp,
        ] {
            assert!(!checks_quota_line(kind, "end_turn", line), "{kind:?}");
        }
    }

    #[test]
    fn antigravity_uses_fresh_plan_usage_before_words() {
        let now = 1_800_000_000;
        let reset = jiff::Timestamp::from_second(now + 5 * 3600)
            .unwrap()
            .to_string();
        let plan = |used: f64| {
            json!({"known": true, "quotas": [
                {"name": "Gemini, 5-hour", "for": {"model": "Gemini"}, "used_percent": used, "resets": reset},
                {"name": "Claude/GPT, weekly", "for": {"model": "Claude/GPT"}, "used_percent": 100.0, "resets": reset}
            ]})
        };
        // Unknown words count when a limit the model draws on is 98% or more, and not when it has room.
        assert_eq!(
            antigravity_limit("⚠ Something else.", "gemini-3-pro", Some(&plan(99.5)), now),
            Some(Limit {
                kind: "Gemini, 5-hour".into(),
                until: Some(now + 5 * 3600),
            })
        );
        assert_eq!(
            antigravity_limit("⚠ Something else.", "gemini-3-pro", Some(&plan(60.0)), now),
            None
        );
        // Old numbers (`as_of`) are ignored for unknown words, and fall back to "quota reached".
        let mut stale = plan(99.5);
        stale["as_of"] = json!(now - 600);
        assert_eq!(
            antigravity_limit("⚠ Something else.", "gemini-3-pro", Some(&stale), now),
            None
        );
        assert_eq!(
            antigravity_limit(
                "⚠ Individual quota reached. Resets in 10m.",
                "gemini-3-pro",
                Some(&stale),
                now
            ),
            Some(Limit {
                kind: String::new(),
                until: Some(now + 600),
            })
        );
        // A limit that already reset does not count.
        let past = jiff::Timestamp::from_second(now - 10).unwrap().to_string();
        let expired = json!({"known": true, "quotas": [
            {"name": "Gemini, 5-hour", "for": {"model": "Gemini"}, "used_percent": 99.5, "resets": past}
        ]});
        assert_eq!(
            antigravity_limit("⚠ Something else.", "gemini-3-pro", Some(&expired), now),
            None
        );
    }

    #[test]
    fn a_late_rest_from_before_a_new_sign_in_is_ignored_and_waiting_turns_move_forward() {
        let dir = testdir::TestDir::new("wr", "void-resume");
        let settings =
            "kinds = \"claude,b\"\n[accounts.b]\nkind = \"claude\"\nlogin_dir = \"~/b\"\n";
        let e = crate::engine::tests::engine_at_home(&dir, settings);
        let now = crate::clock::clock();
        let limit = Limit {
            kind: "five_hour".into(),
            until: Some(now + 3600),
        };
        let before = e.rest_void("claude");
        e.plan_void("b");
        assert!(
            e.rest_from("claude".into(), &limit, before).is_some() && e.resting("claude").is_some()
        );
        e.plan_void("claude");
        assert!(
            e.rest_from("claude".into(), &limit, before).is_none() && e.resting("claude").is_none()
        );
        let ctx = TurnCtx {
            sid: 9,
            task_id: 9,
            plan_void: before,
            ..TurnCtx::for_tests()
        };
        assert!(e.rest_after(&ctx, &limit, None, None).1 && e.resting("claude").is_none());
        let live = e
            .rest_from("claude".into(), &limit, e.rest_void("claude"))
            .unwrap();
        let ins_task = "INSERT INTO tasks (project_id, title, prompt, state, created_ts, kind, workflow, step) VALUES (?1, 't', 'p', 'idle', 1, ?2, 'own', 'review')";
        let ins_res = "INSERT INTO resume_after_limit (session_id, task_id, at, since, prompt, tries) VALUES (?1, ?2, ?3, 1, 'go', ?4)";
        let t1 = e
            .db(|c| {
                let p = project_folder::for_a_test(c, "p", "/nonexistent/p")?;
                let mut first = 0;
                for (sid, kind, tries, at) in [
                    (1, "claude", 0, now + 3600),
                    (2, "claude", 1, now + 300),
                    (3, "b", 0, now + 3600),
                ] {
                    let t = db::insert(c, ins_task, params![p, kind])?;
                    if sid == 1 {
                        first = t;
                    }
                    db::exec(c, ins_res, params![sid, t, at, tries])?;
                }
                db::exec(c, "INSERT INTO message_turns VALUES (42, 7, 3)", [])?;
                keep_rest(c, "b", now + 3600, "seven_day", 1)?;
                Ok(first)
            })
            .unwrap();
        let ctx_live = TurnCtx {
            sid: 42,
            task_id: t1,
            turn_id: 42,
            plan_void: e.rest_void("claude"),
            ..TurnCtx::for_tests()
        };
        assert!(e.rest_after(&ctx_live, &limit, Some(&live), None).1);
        let row = e
            .db(|c| {
                db::one(
                    c,
                    "SELECT chain, hop, extra FROM resume_after_limit WHERE session_id = 42",
                    [],
                )
            })
            .unwrap()
            .unwrap();
        let ex: Value = serde_json::from_str(row["extra"].as_str().unwrap()).unwrap();
        assert_eq!(
            (
                row["chain"].as_i64(),
                row["hop"].as_i64(),
                ex["step"].as_str()
            ),
            (Some(7), Some(3), Some("review/0"))
        );
        e.plan_void("claude");
        let at = |sid: i64| {
            e.db(|c| {
                db::one(
                    c,
                    "SELECT at FROM resume_after_limit WHERE session_id = ?1",
                    params![sid],
                )
            })
            .unwrap()
            .unwrap()["at"]
                .as_i64()
                .unwrap()
        };
        assert!(at(9) <= now && at(1) <= now && at(2) > now && at(3) > now);
    }
}
