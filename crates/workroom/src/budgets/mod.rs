//! Budgets: limits a person sets on what their agents use, and the meter they are counted from.
//!
//! **The meter** (`meter` in `HOME/workroom.db`) has one row for every turn of an agent: when it started, the item,
//! its organization, workflow and step, the account it ran as, and what the agent program itself said the turn
//! used: tokens in, out, read from and written to the cache, a cost in US dollars, and the model. Workroom has no
//! price list and works out no price. The row is filled as the turn's calls go by ([`meter_so_far`]), so a turn that is
//! cut keeps what was counted until then; how a turn's own is told from a program's running total is in [`Count`].
//! What a program did not say is stored as unknown (SQL `NULL`) with the reason in words (`no_cost`, `no_tokens`),
//! never as 0.
//!
//! **A budget** is a table of the settings file, which is the machine's and not an organization's, because it is
//! about the person's money:
//!
//!   [budgets.claude-month]
//!   scope = "account:claude"     # account:ID | org:ID | item | workflow:ORG/ID
//!   measure = "usd"              # usd | tokens | turns
//!   limit = 50
//!   period = "month"             # day | week | month | total
//!   tz = "Europe/Berlin"         # for calendar periods; left out, the machine's own time zone
//!   warn_at = 80                 # percent; left out, 80
//!
//! A day starts at midnight, a week on Monday, a month on its first day, each in the budget's time zone, so a day
//! in which the clocks change is 23 or 25 hours long. A turn belongs to the period it started in.
//!
//! What is decided here and nowhere else: which turns a budget counts ([`Scope::matches`]), what a period is
//! ([`bounds`]), and how much of a budget is used ([`status`]). When a turn may start is `engine/budgets.rs`.

use std::collections::BTreeMap;

use jiff::tz::TimeZone;
use jiff::{Span, Timestamp, ZonedDateTime};
use rusqlite::types::Value as Sql;
use rusqlite::{params, params_from_iter, Connection};
use serde_json::{json, Value};

pub use crate::budget_table::*;
use crate::db;

// The parts of the module, whose items are named as the module's own.
mod count;
pub use count::*;
mod meter;
pub use meter::*;
mod periods;
pub use periods::*;
mod usage;
pub use usage::*;
mod used;
pub use used::*;

/// The organization a task without one is in (`names::DEFAULT_ORG`).
const DEFAULT_ORG: &str = crate::names::DEFAULT_ORG;

impl Scope {
    /// Does the budget count this turn?
    pub fn matches(&self, turn: &Turn) -> bool {
        match self {
            Scope::Account(id) => *id == turn.account,
            Scope::Org(id) => *id == turn.org,
            Scope::Item => true,
            Scope::Workflow { org, id } => *org == turn.org && *id == turn.workflow,
        }
    }

    /// The same as a condition on the meter's rows. `item` is the one item an `item` budget is asked about.
    fn condition(&self, item: Option<i64>) -> (String, Vec<Sql>) {
        match self {
            Scope::Account(id) => ("account = ?".into(), vec![Sql::Text(id.clone())]),
            Scope::Org(id) => ("org = ?".into(), vec![Sql::Text(id.clone())]),
            Scope::Item => match item {
                Some(n) => ("task_id = ?".into(), vec![Sql::Integer(n)]),
                None => ("1 = 1".into(), vec![]),
            },
            Scope::Workflow { org, id } => (
                "org = ? AND workflow = ?".into(),
                vec![Sql::Text(org.clone()), Sql::Text(id.clone())],
            ),
        }
    }
}

impl Measure {
    /// The meter's column that says why a turn has no value of this measure.
    fn why_column(self) -> Option<&'static str> {
        match self {
            Measure::Usd => Some("no_cost"),
            Measure::Tokens => Some("no_tokens"),
            Measure::Turns => None,
        }
    }
}

/// A turn, as far as a budget's scope asks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub task_id: i64,
    pub org: String,
    pub account: String,
    pub workflow: String,
}

#[cfg(test)]
mod tests;
