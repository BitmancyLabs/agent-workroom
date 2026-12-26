//! A budget as the settings file's table says it: what it counts, how much, over what period, and the checks of each word.
//! What the turns used and how much of a budget is left is `budgets/`.

use jiff::tz::TimeZone;
use serde_json::{json, Value};

/// The table of the settings file that holds the budgets, one table per budget id.
pub(crate) const BUDGETS: &str = "budgets";
/// What a budget's table may hold.
pub const BUDGET_KEYS: [&str; 6] = ["scope", "measure", "limit", "period", "tz", "warn_at"];
pub const MAX_ID: usize = 40;
const DEFAULT_WARN_AT: u8 = 80;

/// Lower-case letters, digits, dashes and `_`, at most `max`, with no dash first or last.
fn slug(text: &str, max: usize) -> bool {
    let rule = agent::slug::SlugRule {
        max,
        letter_first: false,
        trailing_dash: false,
        underscore: true,
    };
    agent::slug::slug_ok(text, rule)
}

/// Is this a name a budget can have?
pub fn id_ok(id: &str) -> Result<(), String> {
    let rule = agent::slug::SlugRule {
        max: MAX_ID,
        letter_first: false,
        trailing_dash: false,
        underscore: false,
    };
    if agent::slug::slug_ok(id, rule) {
        Ok(())
    } else {
        Err(format!(
            "a budget is named with at most {MAX_ID} lower-case letters, digits and dashes (got {id:?})"
        ))
    }
}

/// Which turns a budget counts.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Scope {
    /// Every turn that ran as one account: an account of the settings file by its id, or a program's own default
    /// login by the kind's word (`claude`).
    Account(String),
    /// Every turn on an item of one organization.
    Org(String),
    /// Each item by itself: the limit holds for every item, and each is counted alone.
    Item,
    /// Every turn on an item that is on one workflow of one organization.
    Workflow { org: String, id: String },
    /// Every turn on an item of the projects that are in one workspace of one organization now.
    Workspace { org: String, id: String },
    /// Every turn on an item of one project, by its folder, as the project's own table names it.
    Project(String),
}

impl Scope {
    pub fn parse(text: &str) -> Result<Scope, String> {
        let bad = || {
            format!(
                "scope is account:ID, org:ID, workspace:ORG/ID, project:FOLDER (its whole path), item or \
                 workflow:ORG/ID (got {text:?})"
            )
        };
        let named = |id: &str| slug(id, 64).then(|| id.to_string()).ok_or_else(bad);
        let in_org = |both: &str| -> Result<(String, String), String> {
            let (org, id) = both.split_once('/').ok_or_else(bad)?;
            Ok((named(org)?, named(id)?))
        };
        match text.split_once(':') {
            None if text == "item" => Ok(Scope::Item),
            Some(("account", id)) => Ok(Scope::Account(named(id)?)),
            Some(("org", id)) => Ok(Scope::Org(named(id)?)),
            Some(("workflow", both)) => in_org(both).map(|(org, id)| Scope::Workflow { org, id }),
            Some(("workspace", both)) => in_org(both).map(|(org, id)| Scope::Workspace { org, id }),
            Some(("project", folder)) if folder.starts_with('/') => {
                // Projects are named without a slash at the end.
                let named = folder.trim_end_matches('/');
                Ok(Scope::Project(
                    if named.is_empty() { "/" } else { named }.into(),
                ))
            }
            _ => Err(bad()),
        }
    }

    pub fn text(&self) -> String {
        match self {
            Scope::Account(id) => format!("account:{id}"),
            Scope::Org(id) => format!("org:{id}"),
            Scope::Item => "item".into(),
            Scope::Workflow { org, id } => format!("workflow:{org}/{id}"),
            Scope::Workspace { org, id } => format!("workspace:{org}/{id}"),
            Scope::Project(folder) => format!("project:{folder}"),
        }
    }
}

/// What a budget counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Measure {
    /// The cost in US dollars that the agent program reported.
    Usd,
    /// Every token the program reported for the turn: in, out, read from the cache and written to it.
    Tokens,
    /// Turns of an agent, whatever they used. This one can always be counted.
    Turns,
}

impl Measure {
    pub fn parse(text: &str) -> Result<Measure, String> {
        match text {
            "usd" => Ok(Measure::Usd),
            "tokens" => Ok(Measure::Tokens),
            "turns" => Ok(Measure::Turns),
            _ => Err(format!("measure is usd, tokens or turns (got {text:?})")),
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Measure::Usd => "usd",
            Measure::Tokens => "tokens",
            Measure::Turns => "turns",
        }
    }

    /// An amount of this measure, in words.
    pub fn amount(self, n: f64) -> String {
        match self {
            Measure::Usd => format!("${n:.2}"),
            Measure::Tokens => format!("{n:.0} tokens"),
            Measure::Turns => format!("{n:.0} turn{}", if n == 1.0 { "" } else { "s" }),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Period {
    Day,
    Week,
    Month,
    /// No period: everything since the meter began.
    Total,
}

impl Period {
    pub fn parse(text: &str) -> Result<Period, String> {
        match text {
            "day" => Ok(Period::Day),
            "week" => Ok(Period::Week),
            "month" => Ok(Period::Month),
            "total" => Ok(Period::Total),
            _ => Err(format!(
                "period is day, week, month or total (got {text:?})"
            )),
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Period::Day => "day",
            Period::Week => "week",
            Period::Month => "month",
            Period::Total => "total",
        }
    }

    /// "this month", for a sentence.
    pub fn this(self) -> &'static str {
        match self {
            Period::Day => "today",
            Period::Week => "this week",
            Period::Month => "this month",
            Period::Total => "in all",
        }
    }
}

/// A budget as its table says it, each value as text. Empty is not set.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BudgetText {
    pub scope: String,
    pub measure: String,
    pub limit: String,
    pub period: String,
    pub tz: String,
    pub warn_at: String,
}

impl BudgetText {
    pub fn pairs(&self) -> [(&'static str, &str); 6] {
        [
            ("scope", &self.scope),
            ("measure", &self.measure),
            ("limit", &self.limit),
            ("period", &self.period),
            ("tz", &self.tz),
            ("warn_at", &self.warn_at),
        ]
    }
}

/// A budget, read and checked.
#[derive(Debug, Clone, PartialEq)]
pub struct Budget {
    pub id: String,
    pub scope: Scope,
    pub measure: Measure,
    pub limit: f64,
    pub period: Period,
    /// The time zone its calendar periods are in, by its name; none is the machine's own.
    pub tz: Option<String>,
    pub warn_at: u8,
}

impl Budget {
    pub fn parse(id: &str, text: &BudgetText) -> Result<Budget, String> {
        id_ok(id)?;
        let need = |key: &str, v: &str| {
            (!v.is_empty())
                .then_some(())
                .ok_or(format!("a budget needs its {key}"))
        };
        need("scope", &text.scope)?;
        need("measure", &text.measure)?;
        need("limit", &text.limit)?;
        need("period", &text.period)?;
        let scope = Scope::parse(&text.scope)?;
        let measure = Measure::parse(&text.measure)?;
        let period = Period::parse(&text.period)?;
        let limit: f64 = text
            .limit
            .parse()
            .ok()
            .filter(|n: &f64| n.is_finite() && *n > 0.0 && *n <= 1e15)
            .ok_or(format!("limit is a number above 0 (got {:?})", text.limit))?;
        if measure != Measure::Usd && limit.fract() != 0.0 {
            return Err(format!(
                "a limit in {} is a whole number (got {})",
                measure.word(),
                text.limit
            ));
        }
        let warn_at = match text.warn_at.as_str() {
            "" => DEFAULT_WARN_AT,
            t => t
                .parse::<u8>()
                .ok()
                .filter(|n| (1..=100).contains(n))
                .ok_or(format!(
                    "warn_at is a percent from 1 to 100 (got {t:?}); 100 warns of nothing before the limit"
                ))?,
        };
        let tz = (!text.tz.is_empty()).then(|| text.tz.clone());
        if let Some(name) = &tz {
            zone(Some(name))?;
        }
        Ok(Budget {
            id: id.to_string(),
            scope,
            measure,
            limit,
            period,
            tz,
            warn_at,
        })
    }

    pub fn json(&self) -> Value {
        json!({
            "id": self.id, "scope": self.scope.text(), "measure": self.measure.word(), "limit": self.limit,
            "period": self.period.word(), "tz": self.tz, "warn_at": self.warn_at,
        })
    }

    /// "$50.00 this month".
    pub fn how_much(&self) -> String {
        format!("{} {}", self.measure.amount(self.limit), self.period.this())
    }

    /// "$50.00 this month for account:claude", for a sentence.
    pub fn in_words(&self) -> String {
        format!(
            "{} for {}",
            self.how_much(),
            match &self.scope {
                Scope::Item => "each item".to_string(),
                Scope::Workspace { org, id } => format!("the workspace {id} of {org}"),
                Scope::Project(folder) => format!("the project in {folder}"),
                other => other.text(),
            }
        )
    }
}

/// The time zone of a budget: the one it names, from the system's time zone database, or the machine's own.
pub fn zone(name: Option<&str>) -> Result<TimeZone, String> {
    match name {
        Some(name) => TimeZone::get(name).map_err(|e| {
            format!("tz {name:?} is not a time zone this machine knows (a name like Europe/Berlin, or UTC): {e}")
        }),
        None => Ok(TimeZone::system()),
    }
}
