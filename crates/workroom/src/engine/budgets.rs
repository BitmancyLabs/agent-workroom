//! Budgets at work: the check before a turn starts, the meter's row for each turn, and the API.
//!
//! What this file promises:
//!
//! - **A budget is checked when a turn starts, and only then.** Every turn of an agent starts in
//!   `begin_turn_with`, whoever asks for it (the person, a workflow's `start_agent`, Workroom's own retry), and
//!   every one comes through [`Engine::budget_gate`] there. A turn that is running is never ended for a budget:
//!   ending one throws away work that is already paid for, and may leave files half written. So a budget can be
//!   passed by what the turns that were running when it filled up go on to use.
//! - **At or past its limit a budget refuses the turn**, with 409 and why, and writes `budget.stop`. A workflow
//!   whose `start_agent` is refused flags the item for the person, as for any agent that could not be started.
//! - **Past `warn_at` the turn starts**, and the item is told once in the budget's period (`budget.warn`).
//! - **What cannot be measured is said, not counted as 0.** A budget in `usd` or `tokens` adds up what programs
//!   reported. A turn whose program reports none of it starts, and the item is told once in the period that this
//!   budget cannot count it and why (`budget.unmeasured`). The reported part still counts: a budget that is past
//!   its limit by what was reported refuses.
//! - **A person lifts a stop, nobody else.** `POST /api/budgets/ID/allow {"turns": n}` lets `n` more turns
//!   through in the period (`budget.allow`; each turn that uses one writes `budget.pass`), or the person raises
//!   the limit. An allowed turn is used only by a turn that is made: one let through that then cannot start (its
//!   sandbox cannot be made) keeps it, and writes no `budget.pass` or warning; one that is made and whose program
//!   never starts (the meter's `not_started`) gives it back, with `budget.return` beside its `budget.pass`. Workroom never raises one, and never moves work to another account because one is used up
//!   (only an account's own usage limit can, and only with `agent.fallback`: `rest.rs`).
//! - **A command of a workflow is not a turn**: `run_command` calls no model, so no budget counts it, not one in
//!   `turns` either.
//!
//! The budgets are the settings file's as it is now (`Engine::agents`), so a change is used from the next turn.

use std::sync::Arc;

use super::agents_page::SAVING_ORG_FILES;
use super::placing::org_of_budget;
use super::settings_page::SAVING_SETTINGS;
use super::*;
use crate::budgets::{self, Budget, BudgetText, Measure, Reported, Turn, BUDGET_KEYS};
use crate::settings::{self, Settings};

/// Why a turn of Claude Code has no cost where it runs on another server than its own sign-in's: what the program
/// reports is its own estimate from Anthropic's price list. Empty where its cost is kept.
pub(super) fn no_price(agent: &AgentEntry) -> &'static str {
    match agent.server.as_ref() {
        None => "",
        Some(s) if s.key.is_some() => {
            "this account runs on an API key: whoever gave you the key bills you for its use, and Workroom keeps no cost"
        }
        Some(_) => "a model server of your own names no price, so none is kept",
    }
}

/// Why a turn of an agent has no value of a measure before it has run, when that is known: none when its program
/// is expected to report one.
fn expected_missing(agent: &AgentEntry, measure: Measure) -> Option<String> {
    let name = agent.kind.name();
    match (measure, agent.kind.protocol()) {
        (Measure::Turns, _) => None,
        (Measure::Usd, Protocol::Acp) => Some(format!(
            "{name} has reported no cost in US dollars: not every program says what a turn costs, and \
             Workroom works out no price of its own"
        )),
        (Measure::Tokens, Protocol::Acp) => {
            (!budgets::says_tokens(agent.kind)).then(|| no_acp_tokens(agent.kind))
        }
        (Measure::Usd, _) => Some(no_price(agent).to_string()).filter(|w| !w.is_empty()),
        (Measure::Tokens, _) => None,
    }
}

/// Why a budget in `measure` for this agent's account could never count a turn, when that is certain before any
/// turn: Claude Code on a model server of the person's own, or with an API key, never keeps a cost. (An ACP program's cost is optional:
/// it may report one, so such a budget is saved and says when it cannot count.)
fn refused_measure(agent: &AgentEntry, measure: Measure) -> Option<String> {
    match (measure, agent.kind.protocol()) {
        (Measure::Usd, Protocol::Acp) => None,
        (Measure::Usd, _) => Some(no_price(agent).to_string()).filter(|w| !w.is_empty()),
        _ => None,
    }
}

/// The agent an account id names, among those offered for tasks now.
pub(super) fn agent_of_account<'a>(
    agents: &'a crate::settings::Agents,
    id: &str,
) -> Option<&'a AgentEntry> {
    std::iter::once(&agents.every)
        .chain(agents.projects.values())
        .chain(agents.choices.values())
        .find(|a| a.id == id)
}

/// Why an ACP agent's turn that came to its answer has no tokens.
fn no_acp_tokens(kind: AgentKind) -> String {
    let name = kind.name();
    match kind {
        AgentKind::Model => {
            format!("{name}: its model server did not say how many tokens the turn used")
        }
        AgentKind::Pi => format!(
            "{name} did not say how many tokens the turn used: its model server counts none, or its adapter \
             (pi-acp) is older than 0.0.32"
        ),
        AgentKind::Acp => "the agent's program did not say how many tokens the turn used, and not every \
                           program does"
            .to_string(),
        _ => format!("{name} did not say how many tokens the turn used"),
    }
}

/// What [`Engine::budget_gate`] let through, for the turn it was asked about: the budgets the turn goes past on a
/// turn the person allowed, those past their warning, and those that cannot count it, each with its status then.
#[derive(Debug, Default)]
pub(super) struct BudgetPass {
    /// The task it counts on: of a side question, the task that is about.
    task_id: i64,
    /// Whose conversation says it: the turn's own.
    said_on: i64,
    account: String,
    by: String,
    lifted: Vec<(Budget, budgets::Status)>,
    warned: Vec<(Budget, budgets::Status)>,
    unmeasured: Vec<(Budget, budgets::Status, String)>,
}

/// Give back, without a word, the turns allowed past a budget that [`BudgetPass::take_allowed`] used for a turn that
/// was written but never ran (its thread could not be started): nothing was said of them yet
/// ([`Engine::budget_passed`] comes after).
pub(super) fn untake_allowed(c: &Connection, rows: &[i64]) -> Result<(), String> {
    for id in rows {
        db::exec(
            c,
            "UPDATE budget_allowed SET used = used - 1 WHERE id = ?1 AND used > 0",
            params![id],
        )?;
    }
    Ok(())
}

impl BudgetPass {
    /// A budget's line in the record.
    fn detail(&self, b: &Budget, s: &budgets::Status) -> Value {
        json!({"budget": b.id, "scope": b.scope.text(), "measure": b.measure.word(), "limit": b.limit,
            "period": b.period.word(), "period_start": s.start, "period_end": s.end, "spent": s.spent,
            "percent": (s.percent(b) * 10.0).round() / 10.0, "account": self.account, "by": self.by})
    }

    /// Use one allowed turn of each budget the turn goes past, in the same step that makes the turn: an allowance is
    /// used only by a turn that is there. A failure here makes no turn. Returns the rows of `budget_allowed` it
    /// used, so that a turn whose program then never starts gives them back ([`Engine::budget_give_back`]).
    pub(super) fn take_allowed(&self, c: &Connection) -> Result<Vec<i64>, String> {
        let mut used = Vec::new();
        for (b, s) in &self.lifted {
            let item = if b.scope == budgets::Scope::Item {
                self.task_id
            } else {
                0
            };
            if let Some(id) = budgets::allowed_next(c, b, s.start, item)? {
                db::exec(
                    c,
                    "UPDATE budget_allowed SET used = used + 1 WHERE id = ?1",
                    params![id],
                )?;
                used.push(id);
            }
        }
        Ok(used)
    }
}

/// A currency's name as an agent gave it, when it is short and plain.
fn currency(text: &str) -> String {
    let ok =
        !text.is_empty() && text.len() <= 12 && text.chars().all(|c| c.is_ascii_alphanumeric());
    if ok {
        text.to_string()
    } else {
        "another unit".into()
    }
}

/// What a turn's program reported until now: at the turn's end, however it ended, and while it runs.
pub(super) fn reported_of(ctx: &TurnCtx, end: &TurnEnd) -> Reported {
    reported(ctx.kind, ctx.no_price, &ctx.model, end)
}

/// The same, from what it needs of the turn: the program, why its cost is not kept (`no_price`, empty where it is),
/// and the model chosen for the task (kept when the program named none itself).
fn reported(kind: AgentKind, no_price: &str, chosen: &str, end: &TurnEnd) -> Reported {
    let (cost, tokens) = end.count.used();
    let name = kind.name();
    let acp = kind.protocol() == Protocol::Acp;
    let model = match end.model.as_str() {
        "" => chosen.to_string(),
        said => said.to_string(),
    };
    let (cost_usd, no_cost) = match (cost, acp) {
        (_, false) if !no_price.is_empty() => (None, no_price.to_string()),
        (Some(c), _) => (Some(c), String::new()),
        (None, false) if end.result.is_none() => (
            None,
            format!("{name} ended before it had said what the turn cost"),
        ),
        (None, false) => (
            None,
            format!("{name} did not say what the turn cost"),
        ),
        (None, true) => (
            None,
            match &end.acp_cost {
                Some((_, unit)) => format!(
                    "{name} reported a cost in {}, not in US dollars, and Workroom converts nothing",
                    currency(unit)
                ),
                None => format!(
                    "{name} reported no cost: not every program says what a turn costs, and Workroom \
                     works out no price of its own"
                ),
            },
        ),
    };
    let no_tokens = match (tokens, acp) {
        (Some(_), _) => String::new(),
        (None, _) if end.result.is_none() => {
            format!("{name} ended before it had said how many tokens the turn used")
        }
        (None, true) => no_acp_tokens(kind),
        (None, false) if !no_price.is_empty() => {
            format!("{name}: its model server did not say how many tokens the turn used")
        }
        (None, false) => format!("{name} did not say how many tokens the turn used"),
    };
    Reported {
        model,
        tokens,
        cost_usd,
        no_cost,
        no_tokens,
    }
}

/// What a person is told when a budget stopped a turn from starting: why, and what they can do, in words. How a
/// program asks for the same is not in these words (`stop_api`). `budgets`: each as [`Engine::budget_called`] has it.
fn stop_words(why: &[String], budgets: &[String]) -> String {
    // Several are named in `why`, and two of them can count the same thing: a day's and a month's.
    let (its, which) = match budgets {
        [one] => ("its", one.as_str()),
        _ => ("their", "them"),
    };
    format!(
        "no turn was started: {}. Nothing that was running was stopped. To go on, raise {its} limit under \
         Usage and budgets, or allow more turns past {which}; then {}.",
        why.join("; "),
        words_kept::go_on("send your message or choose the outcome again")
    )
}

/// The requests that lift a stop, for a program that calls the API: kept apart from the words a person reads.
fn stop_api(b: &Budget, task_id: i64) -> Value {
    let item = if b.scope == budgets::Scope::Item {
        format!(", \"item\": {task_id}")
    } else {
        String::new()
    };
    json!({
        "allow_more_turns": format!("POST /api/budgets/{}/allow {{\"turns\": N{item}}}", b.id),
        "raise_limit": format!("POST /api/budgets/{} {{\"limit\": N}}", b.id),
    })
}

/// The first letter of a sentence.
fn first(words: &str) -> String {
    let mut letters = words.chars();
    letters
        .next()
        .map_or(String::new(), |c| c.to_uppercase().chain(letters).collect())
}

/// What a person is told after allowing more turns past a budget (`which`, as [`Engine::budget_called`] has it), and how
/// to go on ([`Engine::allowed_go_on`]).
fn allowed_words(left: i64, which: &str, in_period: bool, over: bool, go_on: &str) -> String {
    format!(
        "{left} more turn{} may start past {which}{}{}. {go_on}",
        if left == 1 { "" } else { "s" },
        if in_period { " in this period" } else { "" },
        if over {
            ""
        } else {
            " (it is not used up now, so they are kept until it is)"
        },
    )
}

/// Whether a budget is one of the organization `org`, or of the computer's: it counts neither another one nor an account
/// only others may use.
fn counts_in(agents: &settings::Agents, b: &Budget, org: &str) -> bool {
    match &b.scope {
        budgets::Scope::Account(id) => agents.may_use(id, org),
        _ => org_of_budget(agents, b).is_none_or(|of| of == org),
    }
}

impl Engine {
    /// How the person goes on once more turns are allowed for `item`, or, with 0, for whatever the budget counts: that names
    /// no item, so where any keeps what they said, the words say what is so for each.
    fn allowed_go_on(&self, item: i64) -> String {
        const SAY_AGAIN: &str =
            "send your message again, or choose the item's outcome again, to go on.";
        match self.goes_on_where_kept(item) {
            Some(again) => format!("{} to go on.", first(again)),
            None if item == 0 && self.said_before_anywhere() => {
                format!("Where an item kept what you wrote, run its step again. Else {SAY_AGAIN}")
            }
            None => first(SAY_AGAIN),
        }
    }

    /// What a budget asks of a turn on this task as this agent.
    pub(super) fn budget_turn(task: &Value, agent: &AgentEntry) -> Turn {
        Turn {
            task_id: task["id"].as_i64().unwrap_or(0),
            org: budgets::org_of(task),
            account: agent.id.clone(),
            workflow: task["workflow"].as_str().unwrap_or("").to_string(),
            ..Turn::default()
        }
    }

    /// The same with where the task's project is now, for the budgets that ask.
    fn budget_turn_placed(
        &self,
        task: &Value,
        agent: &AgentEntry,
        agents: &settings::Agents,
    ) -> R<Turn> {
        let project = self.row("projects", turns_project(task))?;
        let folder = project.folder().to_string();
        Ok(Turn {
            project_org: agents.org_of(&folder).to_string(),
            workspace: agents.workspaces.get(&folder).cloned().unwrap_or_default(),
            folder,
            ..Self::budget_turn(task, agent)
        })
    }

    /// What people call the projects and workspaces now.
    fn budget_names(&self, agents: &settings::Agents) -> R<budgets::Names> {
        self.db(|c| places_of(agents).names(c))
    }

    /// What a person calls the account or the workflow a budget counts, by its id where it has no other name. None for the
    /// other scopes.
    fn budget_name(&self, scope: &budgets::Scope) -> Option<String> {
        match scope {
            budgets::Scope::Account(id) => Some(self.account_name(id)),
            budgets::Scope::Workflow { org, id } => {
                let file = crate::orgs::root().and_then(|r| crate::workflows::load(&r, org, id));
                let name = file.and_then(|l| l.usable().ok().map(|w| w.name.clone()));
                Some(name.unwrap_or_else(|| id.clone()))
            }
            _ => None,
        }
    }

    /// What a budget counts, in a sentence, by the names a person gave: "the account Work", "each work item". None where
    /// the names cannot be read.
    fn budget_thing(&self, scope: &budgets::Scope) -> Option<String> {
        use budgets::Scope::{Account, Item, Org, Project, Workflow, Workspace};
        let names = || self.budget_names(&self.agents()).ok();
        match scope {
            Item => Some("each work item".into()),
            Account(_) => Some(format!("the account {}", self.budget_name(scope)?)),
            Workflow { .. } => Some(format!("the workflow {}", self.budget_name(scope)?)),
            Org(id) => Some(format!("the organization {}", names()?.org(id))),
            Workspace { .. } | Project(_) => names()?.words(scope),
        }
    }

    /// A budget in a sentence, as the page's list calls it, and what it allows: "the budget for the account Work" with
    /// "$50.00 this month". The record and the answers for programs keep its id.
    fn budget_called(&self, b: &Budget) -> (String, String) {
        match self.budget_thing(&b.scope) {
            Some(thing) => (format!("the budget for {thing}"), b.how_much()),
            None => (format!("the budget {}", b.id), b.in_words()),
        }
    }

    /// "$50.00 this month for the workspace Marketing": what a budget is, as a person says it.
    fn said_whole(&self, b: &Budget) -> String {
        self.budget_thing(&b.scope).map_or_else(
            || b.in_words(),
            |thing| format!("{} for {thing}", b.how_much()),
        )
    }

    /// A new budget, or one that is to count something else, names a workspace the organization has or a project that is
    /// there. Asked with the organizations' files held, so that no workspace goes meanwhile.
    fn is_there_to_count(&self, scope: &budgets::Scope) -> R<()> {
        match scope {
            budgets::Scope::Workspace { org, id } if !is_workspace(org, id) => {
                let org = self.budget_names(&self.agents())?.org(org);
                let why = budgets::no_workspace(&org, id);
                Err(bad_input(format!("not saved: {why}")))
            }
            budgets::Scope::Project(folder) => {
                let there = self.db(|c| project_folder::at(c, folder))?;
                match there.is_some_and(|p| p["kind"] != chats::CHATS) {
                    true => Ok(()),
                    false => Err(bad_input(budgets::not_a_project(folder))),
                }
            }
            _ => Ok(()),
        }
    }

    /// The budgets of one workspace.
    fn budgets_of_workspace(&self, org: &str, id: &str) -> Vec<Budget> {
        let its = budgets::Scope::Workspace {
            org: org.into(),
            id: id.into(),
        };
        let agents = self.agents();
        let all = agents.budgets.iter().filter(|b| b.scope == its);
        all.cloned().collect()
    }

    /// What is said of a workspace's budgets when it is taken away; empty where it has none. They stay: a person takes a
    /// budget out, and nobody else.
    pub(super) fn left_without(&self, org: &str, id: &str) -> String {
        let all = self.budgets_of_workspace(org, id);
        let much: Vec<String> = all.iter().map(Budget::how_much).collect();
        match much.len() {
            0 => String::new(),
            1 => format!(
                " Its budget ({}) stays under Usage and budgets and counts nothing from now on.",
                much[0]
            ),
            _ => format!(
                " Its budgets ({}) stay under Usage and budgets and count nothing from now on.",
                much.join(", ")
            ),
        }
    }

    /// What is said when a project goes from one workspace to another, each as its organization and id: a budget of either
    /// counts the projects that are in it now, so what the project used goes along. A turn stays with the organization its
    /// task was made in, so only what this one's tasks used does; and to another organization (from `from` to no workspace,
    /// with `left_org`) nothing. Empty where neither has a budget.
    pub(super) fn use_goes_along(
        &self,
        from: Option<(&str, &str)>,
        to: Option<(&str, &str)>,
        left_org: bool,
    ) -> String {
        let of = |at: Option<(&str, &str)>, end: [&str; 2]| {
            let all = at.map_or_else(Vec::new, |(org, id)| self.budgets_of_workspace(org, id));
            let which = self.budget_called(all.first()?).0;
            Some(match all.len() {
                1 => format!("{which} {}", end[0]),
                _ => format!("{} {}", which.replacen("budget", "budgets", 1), end[1]),
            })
        };
        let from = of(from, ["no longer counts it", "no longer count it"]);
        let to = of(to, ["counts it now", "count it now"]);
        let parts: Vec<String> = from.into_iter().chain(to).collect();
        if parts.is_empty() {
            return String::new();
        }
        let what = match left_org {
            true => "What the project has used in this period stays with the organization its tasks were made in",
            false => "What the project's tasks made in this organization have used in this period goes along",
        };
        format!("{what}: {}.", parts.join(", and "))
    }

    /// Once in a budget's period for this key (the item, the limit, the account it is said of): true the first time.
    fn budget_mark(&self, b: &Budget, start: i64, kind: &str, key: &str) -> bool {
        self.db(|c| {
            db::exec(
                c,
                "INSERT OR IGNORE INTO budget_marks (budget, period_start, kind, key, ts) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![b.id, start, kind, key, now()],
            )
        })
        .is_ok_and(|n| n > 0)
    }

    /// What a search through `agent`'s account counts as, for a turn of `task`, and its project; or the budget that is
    /// used up. One in turns does not count searches. A turn the person allowed past a budget is not a search they did.
    pub(super) fn budget_of_search(&self, task: &Value, agent: &AgentEntry) -> R<(Turn, i64)> {
        let (agents, now) = (self.agents(), now());
        let task = self.counted_on(task);
        let turn = match agents.budgets.iter().any(|b| asks_where(&b.scope)) {
            true => self.budget_turn_placed(&task, agent, &agents)?,
            false => Self::budget_turn(&task, agent),
        };
        let counts = |b: &&Budget| b.measure != Measure::Turns && budgets::counts(&b.scope, &turn);
        for b in agents.budgets.iter().filter(counts) {
            let item = (b.scope == budgets::Scope::Item).then_some(turn.task_id);
            let s = self.db(|c| budgets::status(c, b, item, now, &places_of(&agents)))?;
            if s.over(b) {
                let (which, whole) = self.budget_called(b);
                return Err(no(409, format!("{which} ({whole}) is used up")));
            }
        }
        Ok((turn, turns_project(&task)))
    }

    /// Whether an account budget (not in turns) that counts `id` is used up now.
    pub(super) fn account_budget_over(&self, id: &str) -> Option<String> {
        let (agents, now) = (self.agents(), now());
        let places = places_of(&agents);
        agents
            .budgets
            .iter()
            .filter(|b| {
                b.measure != Measure::Turns && b.scope == budgets::Scope::Account(id.into())
            })
            .find(|b| {
                self.db(|c| budgets::status(c, b, None, now, &places))
                    .is_ok_and(|s| s.over(b))
            })
            .map(|b| {
                let (w, h) = self.budget_called(b);
                format!("{w} ({h}) is used up")
            })
    }

    /// Before a turn starts: every budget that counts it is asked. One at or past its limit, with no turn the
    /// person allowed left, refuses the turn. Called under the lock that starts turns one at a time, so two turns
    /// cannot both take the last allowed one.
    ///
    /// What lets the turn start is only decided here: the turn may still not start (its sandbox cannot be made,
    /// the message it was to send has gone), so an allowed turn is used, and `budget.pass`, `budget.warn` and
    /// `budget.unmeasured` are written, by [`Engine::budget_passed`] once the turn is there.
    pub(super) fn budget_gate(
        &self,
        task: &Value,
        agent: &AgentEntry,
        by: &str,
        prev_why: Option<&str>,
    ) -> R<BudgetPass> {
        let agents = self.agents();
        let all = &agents.budgets;
        let task_now = self.counted_on(task);
        let mut turn = Self::budget_turn(&task_now, agent);
        let task_id = turn.task_id;
        let said_on = task["id"].as_i64().unwrap_or(0);
        let mut pass = BudgetPass {
            task_id,
            said_on,
            account: turn.account.clone(),
            by: by.to_string(),
            ..BudgetPass::default()
        };
        if all.is_empty() {
            return Ok(pass);
        }
        if all.iter().any(|b| asks_where(&b.scope)) {
            turn = self.budget_turn_placed(&task_now, agent, &agents)?;
        }
        let places = places_of(&agents);
        let now = now();
        let mut stops: Vec<(Budget, budgets::Status)> = Vec::new();
        let BudgetPass {
            lifted,
            warned,
            unmeasured,
            ..
        } = &mut pass;
        for b in all.iter().filter(|b| budgets::counts(&b.scope, &turn)) {
            let item = (b.scope == budgets::Scope::Item).then_some(task_id);
            let s = self
                .db(|c| {
                    budgets::keep_for(c, b)?;
                    budgets::status(c, b, item, now, &places)
                })
                .map_err(|e| {
                    // A budget that cannot be worked out stops the turn: it is not passed over as if there were none.
                    no(
                        409,
                        format!(
                            "{} could not be checked, so no turn it counts starts: {}",
                            self.budget_called(b).0,
                            e.text
                        ),
                    )
                })?;
            if s.over(b) {
                if s.allowed_left > 0 {
                    lifted.push((b.clone(), s));
                } else {
                    stops.push((b.clone(), s));
                }
                continue;
            }
            if s.warns(b) {
                warned.push((b.clone(), s.clone()));
            }
            // Only for an agent whose program is one that may not report: what Claude Code reports is known.
            let missing = match agent.kind.protocol() {
                Protocol::Acp => {
                    match self.db(|c| budgets::account_reported(c, &agent.id, b.measure))? {
                        Ok(true) => None,
                        Ok(false) => expected_missing(agent, b.measure),
                        Err(why) => Some(why),
                    }
                }
                _ => expected_missing(agent, b.measure),
            };
            if let Some(why) = missing {
                unmeasured.push((b.clone(), s, why));
            }
        }
        if !stops.is_empty() {
            let called: Vec<_> = stops.iter().map(|(b, _)| self.budget_called(b)).collect();
            let why: Vec<String> = stops
                .iter()
                .zip(&called)
                .map(|((b, s), (which, whole))| {
                    format!(
                        "{which} ({whole}) is used up: {} of {} counted{}",
                        b.measure.amount(s.spent),
                        b.measure.amount(b.limit),
                        match s.end {
                            Some(end) => format!(
                                ", until {}",
                                budgets::zone(b.tz.as_deref())
                                    .map(|tz| budgets::shown(end, &tz))
                                    .unwrap_or_default()
                            ),
                            None => String::new(),
                        }
                    )
                })
                .collect();
            let text = stop_words(
                &why,
                &called
                    .into_iter()
                    .map(|(which, _)| which)
                    .collect::<Vec<_>>(),
            );
            let api = stop_api(&stops[0].0, task_id);
            if prev_why != Some(text.as_str()) {
                self.say_budget_stopped(task_id, said_on, &pass, &stops, &text, &api);
            }
            let mut refusal = no(409, text);
            refusal.api = Some(api);
            return Err(refusal);
        }
        Ok(pass)
    }

    fn say_budget_stopped(
        &self,
        task_id: i64,
        said_on: i64,
        pass: &BudgetPass,
        stops: &[(Budget, budgets::Status)],
        text: &str,
        api: &Value,
    ) {
        for (b, s) in stops {
            self.note(task_id, "workroom", "budget.stop", pass.detail(b, s));
        }
        let ids: Vec<_> = stops.iter().map(|(b, _)| b.id.clone()).collect();
        self.emit(
            said_on,
            0,
            "note",
            json!({"text": format!("Budget: {text}"), "error": true, "budget": {"stop": ids, "api": api}}),
        );
    }

    /// Of a turn that budgets stop: whether none but this account's own do, so that it may start on another.
    pub(super) fn its_budgets_alone_stop(&self, task: &Value, agent: &AgentEntry) -> R<bool> {
        let (agents, task) = (self.agents(), self.counted_on(task));
        let mut turn = self.budget_turn_placed(&task, agent, &agents)?;
        turn.account.clear();
        let counted = |b: &&Budget| budgets::counts(&b.scope, &turn);
        for b in agents.budgets.iter().filter(counted) {
            let item = (b.scope == budgets::Scope::Item).then_some(turn.task_id);
            let s = self.db(|c| budgets::status(c, b, item, now(), &places_of(&agents)))?;
            if s.over(b) && s.allowed_left <= 0 {
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// What [`Engine::budget_gate`] decided, said once the turn it let through is there: `budget.pass` for each
    /// allowed turn it used ([`BudgetPass::take_allowed`], in the step that makes the turn), and the budgets' warnings.
    pub(super) fn budget_passed(&self, pass: &BudgetPass) {
        let task_id = pass.task_id;
        let key = |b: &Budget| match b.scope {
            budgets::Scope::Item => task_id.to_string(),
            _ => String::new(),
        };
        // As a sentence begins: "The budget for the workspace Marketing".
        let named = |b: &Budget| {
            let (which, whole) = self.budget_called(b);
            (first(&which), whole)
        };
        for (b, s) in &pass.lifted {
            let (which, whole) = named(b);
            let mut d = pass.detail(b, s);
            d["allowed_turns_left"] = json!(s.allowed_left - 1);
            self.note(task_id, "workroom", "budget.pass", d);
            self.emit(
                pass.said_on,
                0,
                "note",
                json!({"text": format!(
                    "{which} ({whole}) is used up; this turn is one you allowed past it. {} more may start.",
                    s.allowed_left - 1
                ), "budget": {"pass": b.id}}),
            );
        }
        for (b, s) in &pass.warned {
            let once = budgets::warned_key(b, &key(b));
            if self.budget_mark(b, s.start, "warn", &once) {
                let (which, whole) = named(b);
                self.note(task_id, "workroom", "budget.warn", pass.detail(b, s));
                // What one attempt has used gives away who does it, so while that is hidden no amount is told.
                let hidden =
                    b.scope == budgets::Scope::Item && self.hidden_attempt(task_id).is_some();
                let (title, body) = if hidden {
                    (
                        format!("{which} has reached its warning"),
                        "At the limit no turn it counts starts.".to_string(),
                    )
                } else {
                    (
                        format!("{which} is {:.0}% used", s.percent(b)),
                        format!(
                            "{} of {} ({whole}). At the limit no turn it counts starts.",
                            b.measure.amount(s.spent),
                            b.measure.amount(b.limit)
                        ),
                    )
                };
                self.notice(notices::Notice {
                    key: format!("budget-{}-{}-{once}", b.id, s.start),
                    kind: "budget",
                    task_id,
                    room_id: 0,
                    title,
                    body,
                });
                self.emit(
                    pass.said_on,
                    0,
                    "note",
                    json!({"text": format!(
                        "{which} ({whole}) is {:.0}% used: {} of {}. The turn starts. At the limit no turn it counts starts.",
                        s.percent(b), b.measure.amount(s.spent), b.measure.amount(b.limit)
                    ), "budget": {"warn": b.id}}),
                );
            }
        }
        for (b, s, why) in &pass.unmeasured {
            if self.budget_mark(
                b,
                s.start,
                "unmeasured",
                &format!("{}/{}", key(b), pass.account),
            ) {
                let (which, whole) = named(b);
                let mut d = pass.detail(b, s);
                d["why"] = json!(why);
                self.note(task_id, "workroom", "budget.unmeasured", d);
                self.emit(
                    pass.said_on,
                    0,
                    "note",
                    json!({"text": format!(
                        "{which} ({whole}) cannot count this turn, so it does not stop it: {why}. A budget in turns can."
                    ), "budget": {"unmeasured": b.id}}),
                );
            }
        }
    }

    /// A turn whose program never started (the meter's `not_started`) used nothing, and no budget counts it: the
    /// turns a person allowed past a stop that it took ([`BudgetPass::take_allowed`]) are given back, each with
    /// `budget.return` in the record beside the `budget.pass` its start wrote, and a note on the item.
    pub(super) fn budget_give_back(&self, task_id: i64, turn_id: i64, rows: &[i64]) {
        for id in rows {
            let back = self.db(|c| {
                let n = db::exec(
                    c,
                    "UPDATE budget_allowed SET used = used - 1 WHERE id = ?1 AND used > 0",
                    params![id],
                )?;
                if n == 0 {
                    return Ok(None);
                }
                db::one(
                    c,
                    "SELECT budget, period_start, item FROM budget_allowed WHERE id = ?1",
                    params![id],
                )
            });
            let row = match back {
                Ok(Some(row)) => row,
                Ok(None) => continue,
                Err(e) => {
                    eprintln!(
                        "workroom: the turn allowed past a budget that turn {turn_id} took could not be given back: {}",
                        e.text
                    );
                    continue;
                }
            };
            let budget = row["budget"].as_str().unwrap_or("").to_string();
            let its = self
                .agents()
                .budgets
                .iter()
                .find(|b| b.id == budget)
                .cloned();
            let number = |key: &str| row[key].as_i64().unwrap_or(0);
            let (start, item) = (number("period_start"), number("item"));
            let left = its.as_ref().map_or(0, |b| {
                self.db(|c| budgets::allowed_left(c, b, start, item))
                    .unwrap_or(0)
            });
            let which = its.map_or_else(
                || format!("the budget {budget}"),
                |b| self.budget_called(&b).0,
            );
            self.note(
                task_id,
                "workroom",
                "budget.return",
                json!({"budget": budget, "period_start": row["period_start"], "turn": turn_id,
                    "allowed_turns_left": left, "why": budgets::NOT_STARTED}),
            );
            self.emit(
                task_id,
                0,
                "note",
                json!({"text": format!(
                    "The turn's program never started, so it is not one of the turns you allowed past {which}: {left} more may start."
                ), "budget": {"return": budget}}),
            );
        }
    }

    /// The meter's row of a turn that has started. A side question's is its task's, so that what it cost is there and
    /// counted once.
    #[cfg(test)]
    pub(super) fn meter_begin(&self, turn_id: i64, task: &Value, agent: &AgentEntry, by: &str) {
        let counted = self.counted_on(task);
        let begins = Self::meter_row(&counted, agent, by);
        self.db(|c| begins(c, turn_id)).unwrap();
    }

    /// What writes that row, in the step that writes the turn: who looks for the turns an agent has at work finds it with
    /// its agent from the first moment (`agent_stop.rs`). `task` is the row the turn counts on ([`Engine::counted_on`]).
    pub(super) fn meter_row<'a>(
        task: &'a Value,
        agent: &'a AgentEntry,
        by: &'a str,
    ) -> impl Fn(&Connection, i64) -> Result<(), String> + 'a {
        let turn = Self::budget_turn(task, agent);
        let missing =
            [Measure::Usd, Measure::Tokens].map(|m| expected_missing(agent, m).unwrap_or_default());
        move |c, turn_id| {
            budgets::meter_start(
                c,
                turn_id,
                &turn,
                turns_project(task),
                agent.kind.word(),
                task["step"].as_str().unwrap_or(""),
                by,
                [&missing[0], &missing[1]],
                now(),
            )?;
            // And whose turn it is, for as long as its row is there: a later step puts another agent on the task.
            crate::track::turn_begins(c, turn_id, task, now())
        }
    }

    // ------------------------------------------------------------------ the API

    /// The machine's checks without those of the budgets of other organizations than `org`.
    pub(super) fn without_others_budgets(&self, checks: &mut Vec<crate::checks::Check>, org: &str) {
        let agents = self.agents();
        let others: Vec<String> = agents
            .budgets
            .iter()
            .filter(|b| !counts_in(&agents, b, org))
            .map(|b| format!("{}: ", b.id))
            .collect();
        checks.retain(|c| c.name != "budget" || !others.iter().any(|b| c.words.starts_with(b)));
    }

    /// `GET /api/budgets`: each budget with how much of it is used in its period now. Asked for one organization, not
    /// those that count another or an account only others may use, which are `elsewhere`, a number.
    pub fn budgets_view(&self, org: Option<&str>) -> R<Value> {
        let agents = self.agents();
        let now = now();
        let mut out = Vec::new();
        let placing = org.map(|org| self.placing(org)).transpose()?;
        let counts_here = |b: &Budget| org.is_none_or(|org| counts_in(&agents, b, org));
        let places = places_of(&agents);
        let names = match agents.budgets.iter().any(|b| asks_where(&b.scope)) {
            true => Some(self.budget_names(&agents)?),
            false => None,
        };
        for b in agents.budgets.iter().filter(|b| counts_here(b)) {
            let mut v = self.db(|c| budgets::view(c, b, now, &places))?;
            if let Some(its) = names.as_ref().and_then(|names| names.of(&b.scope, org)) {
                v["name"] = json!(its.name);
                v["beside"] = json!(its.beside);
                v["project"] = json!(its.project);
                v["gone"] = json!(its.gone);
            }
            if let Some(name) = self.budget_name(&b.scope) {
                v["name"] = json!(name);
            }
            // Where it is changed: a folder names no organization, and one that is named may have been removed.
            if let Some(of) = org_of_budget(&agents, b) {
                v["org"] = json!(of);
            }
            match &b.scope {
                budgets::Scope::Workspace { org, .. } if !self.is_org(org) => {
                    v["problem"] = json!(format!(
                        "there is no organization {org} any more: this budget counts nothing"
                    ));
                }
                // A task stays with the organization it was made in.
                budgets::Scope::Org(org) | budgets::Scope::Workflow { org, .. }
                    if !self.is_org(org) =>
                {
                    v["problem"] = json!(format!(
                        "there is no organization {org} any more: this budget counts only tasks that were made in it"
                    ));
                }
                budgets::Scope::Workspace { org, id } if v["gone"] == true => {
                    let org = names.as_ref().map_or(org.clone(), |names| names.org(org));
                    v["problem"] = json!(budgets::no_workspace(&org, id));
                }
                _ => {}
            }
            // An account's budget whose program is not expected to report its measure says so before any turn.
            if let budgets::Scope::Account(id) = &b.scope {
                let agent = agent_of_account(&agents, id);
                let known = agent.is_some()
                    || agents.account(id).is_some()
                    || AgentKind::of_default_login(id).is_some();
                if !known {
                    v["problem"] = json!(format!(
                        "there is no account {id}: this budget counts nothing"
                    ));
                }
                let reported = self.db(|c| budgets::account_reported(c, id, b.measure))?;
                let missing = match (agent, reported) {
                    (Some(a), Ok(false)) => expected_missing(a, b.measure),
                    (Some(a), Err(why)) if a.kind.protocol() == Protocol::Acp => Some(why),
                    _ => None,
                };
                if let Some(why) = missing {
                    v["cannot_measure"] = json!(why);
                    if v["unmeasured"].as_array().is_none_or(Vec::is_empty) {
                        v["spent"] = Value::Null;
                        v["percent"] = Value::Null;
                    }
                }
            }
            out.push(v);
        }
        // Two accounts or two workflows of one name are told apart by what the settings file calls them.
        let parts = |v: &Value| {
            let (kind, id) = v["scope"].as_str()?.split_once(':')?;
            let named = matches!(kind, "account" | "workflow");
            named.then(|| (kind.to_string(), v["name"].clone(), id.to_string()))
        };
        let all: Vec<_> = out.iter().filter_map(parts).collect();
        for v in &mut out {
            if let Some((kind, name, id)) = parts(v) {
                let twin = all
                    .iter()
                    .any(|(k, n, i)| *k == kind && *n == name && *i != id);
                v["beside"] = json!(if twin { id } else { String::new() });
            }
        }
        // For the form: which measure each account offered for tasks cannot be counted, and why, before any turn.
        let mut cannot = serde_json::Map::new();
        for a in std::iter::once(&agents.every)
            .chain(agents.projects.values())
            .chain(agents.choices.values())
            .filter(|a| org.is_none_or(|org| agents.may_use(&a.id, org)))
        {
            let why = |m: Measure| expected_missing(a, m).map_or(Value::Null, |w| json!(w));
            let refused = |m: Measure| json!(refused_measure(a, m).is_some());
            cannot.insert(
                a.id.clone(),
                json!({"usd": why(Measure::Usd), "tokens": why(Measure::Tokens),
                    "usd_refused": refused(Measure::Usd), "tokens_refused": refused(Measure::Tokens)}),
            );
        }
        if let Some(placing) = &placing {
            for items in out.iter_mut().filter_map(|v| v["items"].as_array_mut()) {
                items.retain(|i| i["item"].as_i64().and_then(|t| placing.of_task(t)) == org);
            }
        }
        Ok(json!({
            "elsewhere": agents.budgets.len() - out.len(),
            "budgets": out,
            "cannot": cannot,
            "file": settings::file_path().map(|p| p.display().to_string()),
            "keys": BUDGET_KEYS,
            "problem": self.agents_problem(),
        }))
    }

    /// `GET /api/usage?by=account|org|project|workspace|item|model|day&since=`: what the meter holds, added up. Without `since`, this
    /// month in the machine's time zone.
    /// `tz` is the zone whose calendar `since` (a day) and the days of `by=day` are in: the page sends the browser's,
    /// so its days are the person's own. Without it, the machine's; and the machine's too for a name this machine's
    /// time zone database does not have (an older one, or none), so the page still shows the usage: the answer's
    /// `tz` says which zone was counted in, and `tz_unknown` the name that was not. `not_known` says why some turns
    /// have no tokens or no cost, by account.
    /// `org` counts one organization's turns alone, as its budget does: those of tasks made in it. `workspace` counts of
    /// those the ones of one of its workspaces alone ([`Engine::turns_of_workspace`]).
    pub fn usage_view(
        &self,
        by: Option<&str>,
        since: Option<&str>,
        tz: Option<&str>,
        org: Option<&str>,
        workspace: Option<&str>,
    ) -> R<Value> {
        let placing = org.map(|org| self.placing(org)).transpose()?;
        let only = match (workspace.filter(|w| !w.is_empty()), org, &placing) {
            (None, ..) => None,
            (Some(id), Some(org), Some(placing)) => {
                Some(self.turns_of_workspace(placing, org, id)?)
            }
            _ => {
                return Err(bad_input(
                    "say which organization the workspace is in: org=ID",
                ))
            }
        };
        let asked = tz.map(str::trim).filter(|t| !t.is_empty());
        let (tz, unknown) = match asked.map(|name| (name, budgets::zone(Some(name)))) {
            Some((_, Ok(zone))) => (zone, None),
            Some((name, Err(_))) => (jiff::tz::TimeZone::system(), Some(name)),
            None => (jiff::tz::TimeZone::system(), None),
        };
        let by = by.unwrap_or("account");
        let since = match since {
            Some(text) => budgets::since_of(text, &tz).map_err(|e| no(400, e))?,
            None => {
                budgets::bounds(budgets::Period::Month, &tz, now())
                    .map_err(|e| no(500, e))?
                    .0
            }
        };
        let agents = self.agents();
        let places = places_of(&agents);
        let (mut rows, not_known) = {
            let conn = lock(&self.db);
            (
                budgets::usage(&conn, by, since, &tz, org, only.as_ref(), &places)
                    .map_err(|e| no(400, e))?,
                budgets::not_known(&conn, since, org, only.as_ref()).map_err(|e| no(500, e))?,
            )
        };
        // What an item used stays with the organization that paid for it. Its title goes where its project went.
        if let Some(placing) = placing.as_ref().filter(|_| by == "item") {
            for row in rows.iter_mut() {
                if row["item"].as_i64().and_then(|t| placing.of_task(t)) != org {
                    row["title"] = json!("");
                }
            }
        }
        let zone = tz.iana_name();
        let mut answer = json!({"by": by, "since": since, "tz": zone, "usage": rows, "not_known": not_known,
            "note": "Sums are of what the agent programs said they used, counted while they work, so a turn that was cut off is in them. A turn that did not say is counted beside them as not known: more was used than the sum shows."});
        if let Some(name) = unknown {
            answer["tz_unknown"] = json!(name);
        }
        Ok(answer)
    }

    /// An account's budget in a measure its program never reports could never count a turn: refused, with the
    /// measure that can. Only where that is certain before any turn (`refused_measure`); a measure a program may
    /// or may not report is saved, and the budget's row says when it cannot count.
    fn measurable(&self, b: &Budget) -> R<()> {
        let budgets::Scope::Account(id) = &b.scope else {
            return Ok(());
        };
        let agents = self.agents();
        let Some(agent) = agent_of_account(&agents, id) else {
            return Ok(());
        };
        match refused_measure(agent, b.measure) {
            Some(why) => Err(no(
                400,
                format!(
                    "not saved: a budget in dollars for {} could never count a turn: {why}. Count its turns or tokens instead",
                    agents.name_of(agent)
                ),
            )),
            None => Ok(()),
        }
    }

    fn save_budgets(
        self: &Arc<Self>,
        before: &Settings,
        after: &Settings,
        action: &str,
        detail: Value,
    ) -> R<PathBuf> {
        self.save_settings(
            before,
            after,
            super::settings_page::SettingsChange {
                check_key: None,
                action,
                subject: "settings",
                detail,
            },
        )
    }

    /// The ids of budgets that were told of or let past: what is kept of one stays under its id after it was removed, so
    /// an id Workroom makes is none of them. A new budget would begin with the turns that were allowed past the old one.
    fn budget_ids_used(&self) -> R<std::collections::HashSet<String>> {
        let rows = self.db(|c| {
            db::rows(
                c,
                "SELECT budget FROM budget_marks UNION SELECT budget FROM budget_allowed",
                [],
            )
        })?;
        let ids = rows.iter().filter_map(|r| r["budget"].as_str());
        Ok(ids.map(str::to_string).collect())
    }

    /// A new budget: `{"id", "scope", "measure", "limit", "period", "tz", "warn_at"}`. With no `id`, or an empty one, it
    /// gets one made from what it counts and its period, which the answer says.
    pub fn add_budget(self: &Arc<Self>, body: &Value) -> R<Value> {
        let asked = match &body["id"] {
            Value::Null => None,
            Value::String(id) if id.trim().is_empty() => None,
            id => Some(id.as_str().unwrap_or("").trim()),
        };
        if let Some(id) = asked {
            budgets::id_ok(id).map_err(|why| no(400, why))?;
        }
        let text = text_of(body, None);
        let mut budget = Budget::parse(asked.unwrap_or("new"), &text)
            .map_err(|why| no(400, format!("not saved: {why}")))?;
        self.measurable(&budget)?;
        // The organizations' files first, then the settings file, as every change that needs both takes them.
        let _files = lock(&SAVING_ORG_FILES);
        self.is_there_to_count(&budget.scope)?;
        let _one = lock(&SAVING_SETTINGS);
        let before = Settings::load().map_err(unusable)?;
        let taken = |id: &str| before.budget_text(id).is_some();
        // Made with the settings file held, so that two saved at once do not get the same.
        match asked {
            Some(id) if taken(id) => {
                return Err(no(409, format!("there is a budget {id} already")))
            }
            Some(_) => {}
            None => {
                let (names, used) = (self.budget_names(&self.agents())?, self.budget_ids_used()?);
                budget.id = names.made_id(&budget.scope, budget.period, |id| {
                    taken(id) || used.contains(id)
                });
            }
        }
        let id = budget.id.clone();
        let mut after = before.clone();
        after.put_budget(&id, Some(&text));
        let file = self.save_budgets(&before, &after, "settings.budget.add", budget.json())?;
        Ok(json!({
            "ok": true, "budget": budget.json(),
            "said": format!("Budget {id} saved to {}: {}. It is checked before each turn it counts, from the next one.",
                file.display(), self.said_whole(&budget)),
        }))
    }

    /// A budget changed in place. A key the body leaves out stays as it is; an empty value takes it out.
    pub fn change_budget(self: &Arc<Self>, id: &str, body: &Value) -> R<Value> {
        let _files = lock(&SAVING_ORG_FILES);
        let _one = lock(&SAVING_SETTINGS);
        let before = Settings::load().map_err(unusable)?;
        let was = before
            .budget_text(id)
            .ok_or_else(|| not_found("budget", id))?;
        let text = text_of(body, Some(&was));
        let budget =
            Budget::parse(id, &text).map_err(|why| no(400, format!("not saved: {why}")))?;
        if Budget::parse(id, &was).is_ok_and(|w| w == budget) {
            return Ok(json!({"ok": true, "same": true, "budget": budget.json()}));
        }
        self.measurable(&budget)?;
        // What it counts already may be gone: its other values can still be changed. Read as the file's is, which may have
        // the same folder with a slash at the end.
        if budgets::Scope::parse(&was.scope).as_ref() != Ok(&budget.scope) {
            self.is_there_to_count(&budget.scope)?;
        }
        let was = Budget::parse(id, &was).ok();
        if let Some(was) = &was {
            self.db(|c| budgets::keep_for(c, was))?;
        }
        let mut after = before.clone();
        after.put_budget(id, Some(&text));
        let mut detail = budget.json();
        detail["was"] = was.map_or(Value::Null, |w| w.json());
        let file = self.save_budgets(&before, &after, "settings.budget.change", detail)?;
        Ok(json!({
            "ok": true, "budget": budget.json(),
            "said": format!("Budget {id} saved to {}: {}.", file.display(), self.said_whole(&budget)),
        }))
    }

    /// A budget taken out of the file. The meter keeps what it counted.
    pub fn remove_budget(self: &Arc<Self>, id: &str) -> R<Value> {
        let _one = lock(&SAVING_SETTINGS);
        let before = Settings::load().map_err(unusable)?;
        let was = before
            .budget_text(id)
            .ok_or_else(|| not_found("budget", id))?;
        let mut after = before.clone();
        after.put_budget(id, None);
        // As its other entries say it, so that the entry is where the budget was.
        let scope = budgets::Scope::parse(&was.scope).map_or(was.scope, |s| s.text());
        let detail = json!({"id": id, "scope": scope, "measure": was.measure, "limit": was.limit,
            "period": was.period, "tz": was.tz, "warn_at": was.warn_at});
        let file = self.save_budgets(&before, &after, "settings.budget.remove", detail)?;
        Ok(json!({
            "ok": true,
            "said": format!("Budget {id} taken out of {}. Nothing is checked against it from the next turn on; what was metered stays.", file.display()),
        }))
    }

    /// `POST /api/budgets/ID/allow {"turns": n}`: `n` more turns may start past this budget's limit in the
    /// period it is in now. For an `item` budget, `{"item": N}` says for which item.
    pub fn allow_budget(self: &Arc<Self>, id: &str, body: &Value) -> R<Value> {
        let agents = self.agents();
        let b = agents
            .budgets
            .iter()
            .find(|b| b.id == id)
            .ok_or_else(|| not_found("budget", id))?;
        let turns = body["turns"]
            .as_i64()
            .filter(|n| (1..=1000).contains(n))
            .ok_or_else(|| {
                no(
                    400,
                    "send {\"turns\": N}: how many more turns may start, from 1 to 1000",
                )
            })?;
        let item = match (&b.scope, body["item"].as_i64()) {
            (budgets::Scope::Item, Some(n)) => {
                self.no_side_as_task(&n.to_string())?;
                self.row("tasks", n).map_err(named_in_body)?;
                n
            }
            (budgets::Scope::Item, None) => {
                return Err(no(
                    400,
                    "this budget counts each item alone: send {\"turns\": N, \"item\": ID} to say for which item",
                ))
            }
            _ => 0,
        };
        let _one = self.starting.any();
        let s = self.db(|c| {
            budgets::status(c, b, (item > 0).then_some(item), now(), &places_of(&agents))
        })?;
        let detail = json!({"budget": b.id, "scope": b.scope.text(), "measure": b.measure.word(), "limit": b.limit,
            "period": b.period.word(), "period_start": s.start, "period_end": s.end, "spent": s.spent,
            "turns": turns, "item": if item > 0 { json!(item) } else { Value::Null }});
        let subject = if item > 0 {
            subject(item)
        } else {
            "settings".to_string()
        };
        // Written to the record first: a turn that goes past a limit goes by an allowance that is in the record.
        self.rec("person", "budget.allow", &subject, detail)
            .map_err(|e| {
                no(
                    500,
                    format!("not allowed: it could not be written to the record ({e})"),
                )
            })?;
        self.db(|c| budgets::allow(c, b, s.start, item, turns, now()))?;
        let left = s.allowed_left + turns;
        Ok(json!({
            "ok": true, "budget": b.id, "allowed_turns_left": left, "period_end": s.end,
            "said": allowed_words(left, &self.budget_called(b).0, b.period != budgets::Period::Total, s.over(b),
                &self.allowed_go_on(item)),
        }))
    }
}

/// The project a turn of this task is for: a coordinator's the one it coordinates, though it talks in a quick chat.
fn turns_project(task: &Value) -> i64 {
    let number = |key: &str| task[key].as_i64().unwrap_or(0);
    match number("lead_of") {
        0 => number("project_id"),
        led => led,
    }
}

/// Whether an organization has a workspace of this id, also one whose file cannot be used.
fn is_workspace(org: &str, id: &str) -> bool {
    crate::orgs::root().is_some_and(|root| crate::workspaces::is_there(&root, org, id))
}

/// Whether a budget of this scope asks where a task's project is now.
fn asks_where(scope: &budgets::Scope) -> bool {
    use budgets::Scope::{Project, Workspace};
    matches!(scope, Project(_) | Workspace { .. })
}

/// Where each project is, as the agents' settings say it now.
fn places_of(agents: &settings::Agents) -> budgets::Places<'_> {
    budgets::Places {
        orgs: &agents.orgs,
        workspaces: &agents.workspaces,
    }
}

/// A budget's values from the page's JSON: strings or numbers. With `was`, a key the body does not hold keeps
/// its value.
fn text_of(body: &Value, was: Option<&BudgetText>) -> BudgetText {
    let pick = |key: &str, old: Option<&String>| match body.get(key) {
        Some(Value::String(s)) => s.trim().to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Null) | None => old.cloned().unwrap_or_default(),
        Some(_) => "?".into(),
    };
    BudgetText {
        scope: pick("scope", was.map(|w| &w.scope)),
        measure: pick("measure", was.map(|w| &w.measure)),
        limit: pick("limit", was.map(|w| &w.limit)),
        period: pick("period", was.map(|w| &w.period)),
        tz: pick("tz", was.map(|w| &w.tz)),
        warn_at: pick("warn_at", was.map(|w| &w.warn_at)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::budgets::Tokens;

    #[test]
    fn a_stop_is_worded_for_a_person_and_the_requests_are_kept_apart() {
        let text = stop_words(
            &["the budget for the account Work (...) is used up: 3 of 3 counted".into()],
            &["the budget for the account Work".into()],
        );
        assert!(
            text.contains("raise its limit under Usage and budgets, or allow more turns past the budget for the account Work;"),
            "{text}"
        );
        assert!(
            !text.contains("POST") && !text.contains("/api/") && !text.contains('{'),
            "{text}"
        );
        // A day's and a month's of one account: why names each, and what to do does not name the account twice again.
        let work = "the budget for the account Work".to_string();
        let two = stop_words(&["a".into(), "b".into()], &[work.clone(), work.clone()]);
        assert!(
            two.contains(
                "raise their limit under Usage and budgets, or allow more turns past them;"
            ),
            "{two}"
        );
        // Where the words of the start stay with the item, they are not asked for again.
        let again = "then send your message or choose the outcome again.";
        assert!(text.ends_with(again) && two.ends_with(again), "{text}");
        let kept = words_kept::with_words_kept(Some("run this step again"), || {
            stop_words(&["a".into()], std::slice::from_ref(&work))
        });
        assert!(
            kept.ends_with("past the budget for the account Work; then run this step again."),
            "{kept}"
        );
        // No space before the full stop, with a period or without one.
        let total = allowed_words(2, &work, false, true, "Send it.");
        assert!(
            total.starts_with("2 more turns may start past the budget for the account Work. Send"),
            "{total}"
        );
        let month = allowed_words(1, &work, true, false, "Send it.");
        assert!(
            month.starts_with("1 more turn may start past the budget for the account Work in this period (it is not used up now, so they are kept until it is). Send"),
            "{month}"
        );
    }

    /// Said by itself, after the start was refused: it asks what the item keeps.
    #[test]
    fn once_more_turns_are_allowed_words_that_are_kept_are_not_asked_for_again() {
        let dir = testdir::TestDir::new("wr", "allowed-go-on");
        let e = crate::engine::tests::engine_in(&dir, "");
        let old = "Send your message again, or choose the item's outcome again, to go on.";
        let steps = json!({"steps": [{"id": "go", "on": {"enter": ["start_agent"]}}, {"id": "talk", "on": {"comment": ["start_agent"]}}]});
        let task = e
            .db(|c| {
                db::exec(c, "INSERT INTO workflow_versions (sha, workflow, text, parsed, created_ts) VALUES ('w1', 'w', '', ?1, 1)", params![steps.to_string()])?;
                let project = project_folder::for_a_test(c, "p", "/tmp/no-such-project")?;
                db::insert(c, "INSERT INTO tasks (project_id, title, prompt, state, created_ts, workflow, workflow_sha, step, step_ts) \
                               VALUES (?1, 't', 'p', 'idle', 1, 'w', 'w1', 'go', 1)", params![project])
            })
            .unwrap();
        assert_eq!([e.allowed_go_on(task), e.allowed_go_on(0)], [old, old]);
        e.db(|c| db::exec(c, "INSERT INTO workflow_kept (task_id, kind, data, ts) VALUES (?1, ?2, '{\"text\": \"blue\"}', 1)", params![task, words_kept::SAID]))
            .unwrap();
        assert_eq!(e.allowed_go_on(task), "Run this step again to go on.");
        assert_eq!(e.allowed_go_on(task + 1), old, "another item");
        assert_eq!(
            e.allowed_go_on(0),
            "Where an item kept what you wrote, run its step again. Else send your message again, or choose the item's outcome again, to go on."
        );
        // Where running the step again starts no agent, a message does, and brings the kept words with it.
        e.db(|c| {
            db::exec(
                c,
                "UPDATE tasks SET step = 'talk' WHERE id = ?1",
                params![task],
            )
        })
        .unwrap();
        assert_eq!(e.allowed_go_on(task), "Write to the agent to go on.");
    }

    #[test]
    fn a_change_keeps_what_the_body_leaves_out_and_takes_numbers_as_they_are_written() {
        let was = BudgetText {
            scope: "org:acme".into(),
            measure: "usd".into(),
            limit: "5".into(),
            period: "month".into(),
            tz: "UTC".into(),
            warn_at: String::new(),
        };
        let raised = text_of(&json!({"limit": 7.5, "tz": ""}), Some(&was));
        assert_eq!(
            (
                raised.limit.as_str(),
                raised.tz.as_str(),
                raised.scope.as_str()
            ),
            ("7.5", "", "org:acme")
        );
        let new = text_of(
            &json!({"scope": " item ", "limit": 3, "warn_at": "90", "measure": true}),
            None,
        );
        assert_eq!(
            (
                new.scope.as_str(),
                new.limit.as_str(),
                new.warn_at.as_str(),
                new.measure.as_str()
            ),
            ("item", "3", "90", "?")
        );
    }

    #[test]
    fn what_a_program_did_not_report_is_unknown_with_the_reason_and_never_zero() {
        let tokens = Tokens {
            input: 1,
            output: 2,
            cache_read: 3,
            cache_write: 4,
        };
        let with_result = |cost: Option<f64>| {
            let result = json!({"subtype": "success", "total_cost_usd": cost, "usage": {"input_tokens": 1,
                "output_tokens": 2, "cache_read_input_tokens": 3, "cache_creation_input_tokens": 4}});
            let mut end = TurnEnd {
                model: "model-a".into(),
                ..TurnEnd::default()
            };
            end.count.answered(&result);
            end.result = Some(result);
            end
        };
        // Claude Code, signed in: its cost and tokens as reported, and the model that answered.
        let r = reported(AgentKind::Claude, "", "chosen", &with_result(Some(0.25)));
        assert_eq!(
            (
                r.cost_usd,
                r.tokens,
                r.model.as_str(),
                r.no_cost.as_str(),
                r.no_tokens.as_str()
            ),
            (Some(0.25), Some(tokens), "model-a", "", "")
        );
        // A cost of 0 that was reported is 0; no cost reported is unknown.
        assert_eq!(
            reported(AgentKind::Claude, "", "", &with_result(Some(0.0))).cost_usd,
            Some(0.0)
        );
        let r = reported(AgentKind::Claude, "", "", &with_result(None));
        assert!(
            r.cost_usd.is_none() && r.no_cost.contains("did not say what the turn cost"),
            "{r:?}"
        );
        // On a model server of the person's own, Claude Code's estimate is not kept; its tokens are.
        let r = reported(
            AgentKind::Claude,
            "a model server of your own names no price",
            "",
            &with_result(Some(0.25)),
        );
        assert!(
            r.cost_usd.is_none()
                && r.no_cost.contains("model server of your own")
                && r.tokens == Some(tokens)
        );
        // No result at all: nothing is known, and the model is the one chosen for the task.
        let r = reported(AgentKind::Claude, "", "chosen", &TurnEnd::default());
        assert!(r.cost_usd.is_none() && r.tokens.is_none() && r.model == "chosen");
        assert!(
            r.no_cost.contains("before it had said what the turn cost")
                && r.no_tokens.contains("before it had said how many tokens")
        );
        // No result, and it said its total as its calls went by: that is what the turn used.
        let mut cut = TurnEnd::default();
        cut.count.stands_at_about(crate::budgets::Total {
            cost: Some(0.5),
            tokens: Some(tokens),
        });
        let r = reported(AgentKind::Claude, "", "", &cut);
        assert_eq!(
            (r.cost_usd, r.tokens, r.no_cost.as_str()),
            (Some(0.5), Some(tokens), "")
        );
        // An ACP agent: no cost, a cost in another unit, a cost in dollars; tokens where it said some.
        let r = reported(AgentKind::Copilot, "", "", &TurnEnd::default());
        assert!(
            r.cost_usd.is_none()
                && r.no_cost.contains("Copilot CLI reported no cost")
                && r.no_tokens.contains("ended before it had said")
        );
        let answered = || TurnEnd {
            result: Some(json!({"subtype": "end_turn"})),
            ..TurnEnd::default()
        };
        for (kind, said) in [
            (AgentKind::Copilot, "Copilot CLI did not say how many"),
            (AgentKind::Pi, "its model server counts none"),
            (AgentKind::Model, "its model server did not say"),
            (AgentKind::Acp, "not every program does"),
        ] {
            let r = reported(kind, "", "", &answered());
            assert!(r.no_tokens.contains(said), "{r:?}");
        }
        let mut told = answered();
        told.count.turn_stands_at(tokens);
        let r = reported(AgentKind::Antigravity, "", "", &told);
        assert_eq!((r.tokens, r.no_tokens.as_str()), (Some(tokens), ""));
        let credits = TurnEnd {
            acp_cost: Some((3.0, "credits".into())),
            ..TurnEnd::default()
        };
        let r = reported(AgentKind::Antigravity, "", "", &credits);
        assert!(
            r.cost_usd.is_none() && r.no_cost.contains("a cost in credits, not in US dollars"),
            "{r:?}"
        );
        let odd = TurnEnd {
            acp_cost: Some((3.0, "<b>very long unit name</b>".into())),
            ..TurnEnd::default()
        };
        assert!(reported(AgentKind::Acp, "", "", &odd)
            .no_cost
            .contains("a cost in another unit"));
        let mut dollars = TurnEnd::default();
        dollars.count.answered(&json!({"total_cost_usd": 0.02}));
        let r = reported(AgentKind::Acp, "", "", &dollars);
        assert_eq!((r.cost_usd, r.no_cost.as_str()), (Some(0.02), ""));
    }
}
