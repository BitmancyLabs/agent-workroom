//! Area: Accounts and agents.
//!
//! The part of an account's plan the person keeps for themselves (`agent.keep_for_me`, docs/agents.md): once one of its
//! limits is used past it, the turns they did not ask for wait in the line of turns (`turn_line.rs`) until it resets.
//!
//! - **How much is used is kept in the database**, a row for each limit of an account (`account_use`), whether or not a
//!   part of it is kept: only a newer good answer of its program (`plan_usage/`) writes or removes one. So a look that
//!   fails, and a restart, change nothing of it. A row is void once its limit has reset (after a day where no reset
//!   time was given), and all of an account's are with a new sign-in. With no row, nothing is held.
//! - **It is asked again** before a turn that may be held starts, when the last answer is older than a few minutes, and
//!   as soon as a limit has reset. While a limit holds turns and its reset time is known, once an hour is enough.
//! - **A limit holds only the turns that draw on it** ([`draws`]): one that no turn of an agent uses is not kept here at
//!   all, and one model's own holds the turns on that model and those whose model is not known.
//! - **No agent program is named here.** What each says of its limits is read in its own file of `plan_usage/`.
//! - **A held turn may go on with the next account** (`agent.kept_goes_on`). What holds it ([`Engine::kept_back`]) is asked as
//!   ever, so the person still sends it on its own account; where it may go is another question ([`Engine::kept_goes_on`]).

use super::accounts::{usage_of, Afresh};
use super::*;

/// How often an account is asked while a limit of it holds turns: with its reset time known, and without. In seconds.
const LOOK_EVERY: (i64, i64) = (3600, 300);
/// How long a limit without a reset time holds after its numbers were given, in seconds.
const WITHOUT_RESET: i64 = 24 * 3600;

/// What of it is kept in memory only.
#[derive(Default)]
pub(super) struct Looks {
    /// When each account was last asked for the sake of a turn.
    last: HashMap<String, i64>,
    /// How often an account's rows were made void: an answer to a question from before that is of the sign-in before.
    void: u64,
    /// The same per account, for usage-limit rests (`rest.rs`, `searcher/may.rs`).
    rest_void: HashMap<String, u64>,
    /// What held the turn of each task in line when that was last looked along, and whether it goes on elsewhere.
    held: HashMap<i64, (KeptBack, bool)>,
    /// The accounts that refused a turn of a task which was to go on with them (`turn/moving.rs`), the last one last.
    passed: HashMap<i64, Vec<String>>,
    /// What the turns of each account said of its plan: only shown, and nothing here goes by it
    /// (`plan_usage/from_turn.rs`). It is here because a new sign-in makes it void with the rest.
    in_turns: HashMap<String, plan_usage::from_turn::Said>,
}

/// A limit of an account that is past the part the person keeps, and until when it holds.
#[derive(Clone, Debug)]
pub(super) struct KeptBack {
    pub limit: String,
    pub used: f64,
    pub keep: u64,
    until: i64,
    /// It resets then, as its program said.
    resets: bool,
}

impl KeptBack {
    /// Why a turn waits and until when, for a person; `name` is what they call the account.
    pub(super) fn why(&self, name: &str) -> String {
        format!(
            "you {}. It starts by itself {}",
            self.past(name),
            self.starts()
        )
    }

    /// Why a search is not made in a turn the person did not ask for, for its agent.
    pub(super) fn no_search(&self, name: &str) -> String {
        format!(
            "The person keeps the last {}% of {name} for themselves, and {}% of a limit is used. A turn they did not ask \
             for can search with it again {}",
            self.keep,
            self.used,
            self.starts()
        )
    }

    /// What is past the mark, after "you".
    pub(super) fn past(&self, name: &str) -> String {
        format!(
            "keep the last {}% of {name} for yourself, and its “{}” is {}% used",
            self.keep, self.limit, self.used
        )
    }

    /// When it goes on, after "it starts by itself".
    pub(super) fn starts(&self) -> String {
        let when = rest::when(self.until);
        if self.resets {
            format!("when the limit resets, {when}")
        } else {
            format!("once less of it is used, {when} at the latest")
        }
    }
}

/// Whether a turn on `model` draws on a limit that is for the model or models `of`, as its maker calls them ("Opus",
/// "Claude Opus", "Claude/GPT"); empty is for all of them. A model that is not known may be any.
pub(super) fn draws(of: &str, model: &str) -> bool {
    let model = model.to_lowercase();
    if of.is_empty() || ["", "default", "auto", "best", "opusplan"].contains(&model.as_str()) {
        return true;
    }
    of.to_lowercase().split(['/', ',']).any(|one| {
        let mut words: Vec<&str> = one
            .split(|c: char| !c.is_alphanumeric())
            .filter(|w| w.contains(char::is_alphabetic))
            .collect();
        // The maker's word is left out of many a model's short name.
        if words.len() > 1 && ["claude", "gpt", "gemini"].contains(&words[0]) {
            words.remove(0);
        }
        !words.is_empty() && words.iter().all(|w| model.contains(w))
    })
}

/// The limits of an account's `usage` that a turn may draw on: name, model, percent used, when it resets (0 where that
/// is not known). Of two with one name, the one that is used more.
pub(super) fn limits_of(usage: &Value) -> Vec<(&str, &str, f64, i64)> {
    let mut limits: Vec<(&str, &str, f64, i64)> = Vec::new();
    for q in usage["quotas"].as_array().into_iter().flatten() {
        let of = match &q["for"] {
            Value::Null => "",
            of => match of["model"].as_str() {
                Some(model) => model,
                None => continue,
            },
        };
        let (Some(name), Some(used)) = (q["name"].as_str(), q["used_percent"].as_f64()) else {
            continue;
        };
        let resets = q["resets"].as_str().and_then(|t| t.parse().ok());
        let resets = resets.map_or(0, |t: jiff::Timestamp| t.as_second());
        match limits.iter_mut().find(|l| l.0 == name) {
            Some(l) if l.2 >= used => {}
            Some(l) => *l = (name, of, used, resets),
            None => limits.push((name, of, used, resets)),
        }
    }
    limits
}

/// Whether an account's `usage` says of a limit how much is used, so that a part of it can be kept.
pub(super) fn can_be_kept(usage: &Value) -> bool {
    !limits_of(usage).is_empty()
}

/// Whether the person asked for a turn, by who starts it and what set it off. A turn that "person" starts because
/// something else happened (the task it waited for was finished, say) is not theirs.
pub(super) fn asked_by_person(by: &str, principal: &str) -> bool {
    principal == "person" || by == "person" && principal.is_empty()
}

/// The same of a turn that waits in line, by its row.
pub(super) fn row_of_person(row: &Value) -> bool {
    let text = |key: &str| row[key].as_str().unwrap_or("");
    let extra: Value = serde_json::from_str(text("extra")).unwrap_or_default();
    text("how") == "message"
        || extra["for_person"] == true
        || extra["goes_on"] == true
        || asked_by_person(text("by"), text("principal"))
}

impl Engine {
    /// The last percent of an account's limits that the person keeps, if any.
    pub(super) fn keeps(&self, account: &str) -> Option<u64> {
        let agents = self.agents();
        let its = agents.keep_for_me.iter().find(|(id, _)| id == account);
        its.map(|(_, n)| *n)
    }

    /// The limit of the account that holds a background turn on `model` now: the one that does so longest.
    pub(super) fn kept_back(&self, account: &str, model: &str) -> Option<KeptBack> {
        let keep = self.keeps(account)?;
        let rows = self.db(|c| {
            db::rows(
                c,
                "SELECT * FROM account_use WHERE account = ?1 AND used >= ?2 \
                 AND CASE resets WHEN 0 THEN seen + ?3 ELSE resets END > ?4",
                params![
                    account,
                    100 - keep as i64,
                    WITHOUT_RESET,
                    crate::clock::clock()
                ],
            )
        });
        rows.ok()?
            .iter()
            .filter(|r| draws(r["model"].as_str().unwrap_or(""), model))
            .map(|r| {
                let at = |key: &str| r[key].as_i64().unwrap_or(0);
                let resets = at("resets") > 0;
                KeptBack {
                    limit: r["name"].as_str().unwrap_or("").to_string(),
                    used: r["used"].as_f64().unwrap_or(0.0),
                    keep,
                    until: if resets {
                        at("resets")
                    } else {
                        at("seen") + WITHOUT_RESET
                    },
                    resets,
                }
            })
            .max_by_key(|k| k.until)
    }

    /// Where a turn that nobody asked for goes on when a kept part would hold it on `own`: the next account that can run it, is
    /// not past its kept part and did not refuse it. Where `own` rests, the one that takes over is asked about. None: waits.
    pub(super) fn kept_goes_on(&self, task_id: i64, own: &str, model: &str) -> Option<rest::Moved> {
        let agents = self.agents();
        if !agents.kept_goes_on || self.is_side(task_id) {
            return None;
        }
        // Another program does not take the model along (`who_runs.rs`).
        let program = |a: &str| budgets::agent_of_account(&agents, a).map(who_runs::program_of);
        let same = |a: &str| program(a) == program(own);
        let kept_on = |a: &str| self.kept_back(a, if same(a) { model } else { "" });
        let first = match self.can_run(own) {
            true => own.to_string(),
            false => self.fallback_from(own, task_id)?,
        };
        let kept = kept_on(&first)?;
        let passed = self.passed_over(task_id);
        let can = |a: &str| self.can_run(a) && !passed.contains(&a.into()) && kept_on(a).is_none();
        Some(rest::Moved {
            from: own.to_string(),
            to: self.fallbacks(own, task_id, can)?.into_iter().next()?,
            until: self.resting(own).map(|(until, _)| until),
            kept: (first == own).then_some(kept),
            back: false,
        })
    }

    pub(super) fn passed_over(&self, task_id: i64) -> Vec<String> {
        let looks = lock(&self.plan_looks);
        looks.passed.get(&task_id).cloned().unwrap_or_default()
    }

    /// An account refused the task's turn; or, with none, that turn has started or is not in the line any more.
    pub(super) fn pass_over(&self, task_id: i64, account: Option<&str>) {
        let passed = &mut lock(&self.plan_looks).passed;
        match account {
            Some(account) => passed.entry(task_id).or_default().push(account.into()),
            None => drop(passed.remove(&task_id)),
        }
    }

    /// [`Engine::held_in_line`] where the turn waits for the reset, for a sender who is told of it: else it waits for room.
    pub(super) fn kept_in_line(&self, task_id: i64) -> Option<KeptBack> {
        let (kept, goes) = self.held_in_line(task_id)?;
        (!goes).then_some(kept)
    }

    /// The limit that holds the turn of a task that waits in line, for whoever asks from below the line itself: as the
    /// line found it last, which knows the agent that takes the turn. And whether it goes on with another account.
    pub(super) fn held_in_line(&self, task_id: i64) -> Option<(KeptBack, bool)> {
        let row = self.db(|c| {
            let sql = "SELECT * FROM turn_line WHERE task_id = ?1 AND now = 0";
            db::one(c, sql, params![task_id])
        });
        row.ok().flatten().filter(|r| !row_of_person(r))?;
        lock(&self.plan_looks).held.get(&task_id).cloned()
    }

    /// The line found that this holds the task's turn, or that nothing of a plan does.
    pub(super) fn kept_found(&self, task_id: i64, kept: Option<(KeptBack, bool)>) {
        let held = &mut lock(&self.plan_looks).held;
        match kept {
            Some(kept) => held.insert(task_id, kept),
            None => held.remove(&task_id),
        };
    }

    /// How often an account's rows were made void so far: read before a question, for [`Engine::plan_told`].
    pub(super) fn plans_void(&self) -> u64 {
        lock(&self.plan_looks).void
    }

    /// How often `account`'s sign-in was made void so far.
    pub(super) fn rest_void(&self, account: &str) -> u64 {
        lock(&self.plan_looks)
            .rest_void
            .get(account)
            .copied()
            .unwrap_or(0)
    }

    /// Run `f` while `account`'s sign-in count is still `void`, holding `plan_looks` (`plan_void` waits for it).
    pub(super) fn with_rest_void<T>(
        &self,
        account: &str,
        void: u64,
        f: impl FnOnce() -> T,
    ) -> Option<T> {
        let looks = lock(&self.plan_looks);
        (looks.rest_void.get(account).copied().unwrap_or(0) == void).then(f)
    }

    /// Keep what an account's program said of its limits. An answer it did not give now, or none, changes nothing.
    pub(super) fn plan_told(&self, account: &str, status: &Value, usage: &Value, void: u64) {
        let limits = limits_of(usage);
        let answered = usage["quotas"].as_array().is_some_and(|q| !q.is_empty());
        let none = usage["no_limits"] == true || status["signed_in"] == false;
        let looks = lock(&self.plan_looks);
        if usage["asking"] == true || looks.void != void || !(answered || none) {
            return;
        }
        let seen = usage["as_of"].as_i64().unwrap_or(crate::clock::clock());
        let kept = self.db(|c| {
            let tx = db::write_tx(c)?;
            forget(&tx, account)?;
            for (name, model, used, resets) in &limits {
                db::exec(
                    &tx,
                    "INSERT INTO account_use (account, name, model, used, resets, seen) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                    params![account, name, model, used, resets, seen],
                )?;
            }
            tx.commit().map_err(|e| format!("database: {e}"))
        });
        if let Err(e) = kept {
            eprintln!(
                "workroom: how much of a plan is used could not be kept: {}",
                e.text
            );
        }
    }

    /// The account has a new sign-in, or is another login or gone: what its limits and rest were is no longer true of it.
    pub(super) fn plan_void(&self, account: &str) {
        let had_rest = std::cell::Cell::new(false);
        {
            let mut looks = lock(&self.plan_looks);
            looks.void += 1;
            *looks.rest_void.entry(account.into()).or_default() += 1;
            looks.last.remove(account);
            looks.in_turns.remove(account);
            looks
                .passed
                .values_mut()
                .for_each(|list| list.retain(|a| a != account));
            looks.passed.retain(|_, list| !list.is_empty());
            // Nor does it rest for a limit that the sign-in before had reached (`rest.rs`).
            self.save_once(&format!("forgetting what was used of {account}"), |c| {
                forget(c, account)?;
                let sql = "DELETE FROM account_rest WHERE account = ?1";
                had_rest.set(db::exec(c, sql, params![account])? > 0);
                Ok(())
            });
        }
        if had_rest.get() {
            self.resume_after_void();
        }
    }

    /// Keep what a turn that began at `void` said of its account's plan, to be shown. Whether its quotas are others than
    /// before.
    pub(super) fn turn_said(
        &self,
        account: &str,
        void: u64,
        said: plan_usage::from_turn::Said,
    ) -> bool {
        let mut looks = lock(&self.plan_looks);
        if looks.void != void {
            return false;
        }
        let quotas = said.1.clone();
        let before = looks.in_turns.insert(account.to_string(), said);
        before.is_none_or(|(_, was)| was != quotas)
    }

    /// What the turns of an account said last of its plan, and when.
    pub(super) fn said_in_turn(&self, account: &str) -> Option<plan_usage::from_turn::Said> {
        lock(&self.plan_looks).in_turns.get(account).cloned()
    }

    /// Whether to ask an account now for the sake of a turn on `model`, which is then counted as asked.
    fn plan_look_due(&self, account: &str, model: &str) -> bool {
        if self.keeps(account).is_none() {
            return false;
        }
        let every = match self.kept_back(account, model) {
            None => 0,
            Some(k) if k.resets => LOOK_EVERY.0,
            Some(_) => LOOK_EVERY.1,
        };
        let now = crate::clock::clock();
        let mut looks = lock(&self.plan_looks);
        let due = looks
            .last
            .get(account)
            .is_none_or(|t| !(0..every).contains(&(now - t)));
        if due {
            looks.last.insert(account.to_string(), now);
        }
        due
    }

    /// Before a turn the person did not ask for: how much of its account's plan is used, asked of the program when the
    /// last answer is too old, which can take some seconds. No lock is held.
    pub(super) fn look_at_plan(&self, account: &str, model: &str) {
        if self.plan_look_due(account, model) {
            self.ask_plan(account, Afresh::Due);
        }
    }

    pub(super) fn ask_plan(&self, account: &str, afresh: Afresh) -> Option<Value> {
        let void = self.plans_void();
        let agents = self.agents();
        let home = agents.every.user_home.clone();
        let home = home.or_else(crate::paths::user_home);
        let rows = self.account_rows(&agents, home.as_deref());
        let row = rows
            .iter()
            .find(|r| r.id == account && r.server.is_none())?;
        let (version, status) = agents_page::probe(
            row.kind,
            row.program.as_deref(),
            &row.env,
            row.login_file.as_deref(),
            row.sign_in,
            false,
        );
        let version = version.as_ref().ok().map(String::as_str);
        let usage = usage_of(row, version, &status, afresh);
        self.plan_told(account, &status, &usage, void);
        Some(usage)
    }

    /// The accounts whose limits hold turns now are asked now and then, each on a thread of its own.
    pub(super) fn plans_tick(self: &Arc<Self>, holding: HashSet<String>) {
        for account in holding {
            if self.plan_look_due(&account, "") {
                let me = self.clone();
                let _ = std::thread::Builder::new()
                    .name("plan-look".into())
                    .spawn(move || {
                        me.ask_plan(&account, Afresh::Due);
                    });
            }
        }
    }
}

fn forget(c: &Connection, account: &str) -> Result<usize, String> {
    let sql = "DELETE FROM account_use WHERE account = ?1";
    db::exec(c, sql, params![account])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_limit_is_drawn_on_by_the_turns_of_its_models_and_by_those_whose_model_is_not_known() {
        for (of, model, yes) in [
            ("", "claude-opus-5-6", true),
            ("Opus", "claude-opus-5-6", true),
            ("Opus", "opus[1m]", true),
            ("Opus", "sonnet", false),
            ("Claude Opus", "opus", true),
            ("Fable 5.2", "claude-fable-5-2", true),
            ("Opus", "", true),
            ("Opus", "default", true),
            ("Claude/GPT", "gpt-5", true),
            ("Claude/GPT", "gemini-3-pro", false),
            ("Gemini", "gemini-3-pro", true),
            ("5", "gpt-5", false),
        ] {
            assert_eq!(draws(of, model), yes, "{of:?} {model:?}");
        }
    }

    /// The answers of Copilot CLI and Antigravity CLI as `plan_usage/` gives them.
    #[test]
    fn any_programs_limits_are_kept_but_those_no_turn_uses() {
        let copilot = json!({"quotas": [
            {"name": "Monthly allowance", "used_percent": 90.0, "resets": "2031-01-01T00:00:00Z"},
            {"name": "Chat", "unlimited": true},
            {"name": "Completions", "used_percent": 100.0, "for": "none"}]});
        assert_eq!(
            limits_of(&copilot),
            [("Monthly allowance", "", 90.0, 1_924_992_000)]
        );
        let antigravity = json!({"quotas": [
            {"name": "Gemini, weekly", "used_percent": 85.0, "for": {"model": "Gemini"}},
            {"name": "Gemini, weekly", "used_percent": 12.0, "for": {"model": "Gemini"}}]});
        assert_eq!(
            limits_of(&antigravity),
            [("Gemini, weekly", "Gemini", 85.0, 0)]
        );
        for nothing in [
            json!({"known": false, "why": "no"}),
            json!({"quotas": [{"name": "Completions", "used_percent": 100.0, "for": "none"}]}),
        ] {
            assert!(!can_be_kept(&nothing), "{nothing}");
        }
    }

    #[test]
    fn what_the_person_asked_for_is_told_from_what_something_else_set_off() {
        for (by, principal, yes) in [
            ("person", "", true),
            ("person", "person", true),
            ("workflow:own/code", "person", true),
            // A task that starts once another is finished, though it was the person who said so.
            ("person", "links", false),
            ("workflow:own/code", "turn:4", false),
            ("workflow:own/code", "schedule:own/code", false),
            ("workroom", "message:3", false),
            ("workroom", "", false),
        ] {
            assert_eq!(asked_by_person(by, principal), yes, "{by} {principal}");
        }
        let row = |how: &str, extra: Value| json!({"how": how, "by": "workroom", "principal": "", "extra": extra.to_string()});
        assert!(!row_of_person(&row("turn", json!({}))));
        assert!(!row_of_person(
            &json!({"how": "turn", "by": "workroom", "extra": ""})
        ));
        assert!(row_of_person(&row("message", json!({}))));
        assert!(row_of_person(&row("turn", json!({"for_person": true}))));
        assert!(row_of_person(&row("turn", json!({"goes_on": true}))));
    }

    /// What a failed look, a changed mark, a reset and a new sign-in do to what is kept.
    #[test]
    fn only_a_newer_answer_a_reset_or_a_new_sign_in_ends_what_a_limit_holds() {
        let dir = testdir::TestDir::new("wr", "kept-for-me");
        let e = crate::engine::tests::engine_in(&dir, "keep_for_me = \"claude=20\"\n");
        let yes = json!({"known": true, "signed_in": true});
        let used = |n: f64| {
            json!({"quotas": [
                {"name": "5-hour limit", "used_percent": 37.0, "resets": "2099-01-01T00:00:00Z"},
                {"name": "Weekly limit", "used_percent": n, "resets": "2099-01-08T00:00:00Z"}]})
        };
        let holds = || e.kept_back("claude", "opus").map(|k| k.limit);
        assert_eq!(holds(), None, "nothing is known");
        e.plan_told("claude", &yes, &used(79.9), e.plans_void());
        assert_eq!(holds(), None);
        e.plan_told("claude", &yes, &used(80.0), e.plans_void());
        assert_eq!(holds().as_deref(), Some("Weekly limit"));
        // A look that fails, and numbers that are being asked for again, say nothing new.
        let failed = json!({"known": true, "plan_why": "no network"});
        e.plan_told("claude", &yes, &failed, e.plans_void());
        let mut old = used(1.0);
        old["asking"] = json!(true);
        e.plan_told("claude", &yes, &old, e.plans_void());
        assert!(holds().is_some());
        // An answer to a question from before a new sign-in is not of this one.
        let before = e.plans_void();
        e.plan_void("claude");
        assert_eq!(holds(), None);
        e.plan_told("claude", &yes, &used(90.0), before);
        assert_eq!(holds(), None);
        e.plan_told("claude", &yes, &used(90.0), e.plans_void());
        assert!(holds().is_some());
        // One that has reset is void by itself, and one with no reset time holds for a day.
        let past = json!({"quotas": [{"name": "Weekly limit", "used_percent": 99.0, "resets": "2020-01-01T00:00:00Z"}]});
        e.plan_told("claude", &yes, &past, e.plans_void());
        assert_eq!(holds(), None);
        let now = crate::clock::clock();
        for (seen, yes_still) in [(now - 3600, true), (now - 25 * 3600, false)] {
            let open =
                json!({"as_of": seen, "quotas": [{"name": "Weekly limit", "used_percent": 99.0}]});
            e.plan_told("claude", &yes, &open, e.plans_void());
            assert_eq!(holds().is_some(), yes_still);
        }
        // Signed out, or on a sign-in without limits, there is nothing to hold.
        e.plan_told("claude", &yes, &used(90.0), e.plans_void());
        e.plan_told("claude", &yes, &json!({"no_limits": true}), e.plans_void());
        assert_eq!(holds(), None);
    }

    #[test]
    fn plan_void_clears_rest_and_passed_over_for_that_account_only() {
        let dir = testdir::TestDir::new("wr", "void-rest");
        let e = crate::engine::tests::engine_in(&dir, "");
        let until = crate::clock::clock() + 3600;
        e.db(|c| {
            rest::keep_rest(c, "claude", until, "five_hour", 1)?;
            rest::keep_rest(c, "b", until, "seven_day", 1)
        })
        .unwrap();
        e.pass_over(1, Some("claude"));
        e.pass_over(1, Some("b"));
        let before = e.rest_void("claude");
        let b_before = e.rest_void("b");
        e.plan_void("claude");
        assert!(e.resting("claude").is_none() && e.resting("b").is_some());
        assert_eq!(e.passed_over(1), vec!["b"]);
        assert!(e.with_rest_void("claude", before, || 1).is_none());
        assert_eq!(
            e.with_rest_void("claude", e.rest_void("claude"), || 1),
            Some(1)
        );
        assert_eq!(e.with_rest_void("b", b_before, || 1), Some(1));
    }
}
