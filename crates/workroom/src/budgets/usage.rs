//! Usage by account, organization, project, workspace, item, model or day.

use super::*;

// ---------------------------------------------------------------------------------------------- usage

/// The turns of the meter `m` since ?1, of the organization ?2 alone when one is given, and of the tasks ?3 and the
/// projects ?5 (or of all but those, when ?4 is 0) when they are given.
const COUNTED: &str =
    "m.started_ts >= ?1 AND (?2 IS NULL OR COALESCE(NULLIF(m.org, ''), 'default') = ?2) \
     AND (?3 IS NULL OR (m.task_id IN (SELECT value FROM json_each(?3)) \
        OR m.project_id IN (SELECT value FROM json_each(?5))) = ?4)";

/// Which turns are counted alone: those of these tasks, and those that were for these projects. A coordinator that was
/// replaced is no task of its project any more, and what it used is still the project's.
pub struct Only {
    pub tasks: Vec<i64>,
    pub projects: Vec<i64>,
    /// All the others instead.
    pub but: bool,
}

/// `only` as the three values [`COUNTED`] takes.
fn told(only: Option<&Only>) -> (Option<String>, bool, Option<String>) {
    let text = |ids: &Vec<i64>| json!(ids).to_string();
    (
        only.map(|o| text(&o.tasks)),
        only.is_none_or(|o| !o.but),
        only.map(|o| text(&o.projects)),
    )
}

/// What [`usage`] can add up by.
const BY: [&str; 7] = [
    "account",
    "org",
    "project",
    "workspace",
    "item",
    "model",
    "day",
];

/// What one row of [`usage`] adds up.
#[derive(Default)]
struct Sum {
    turns: i64,
    cost: Option<f64>,
    tokens: Option<Tokens>,
    no_cost: i64,
    no_tokens: i64,
    /// The searches, and how many of them reported no cost and no tokens.
    searches: [i64; 3],
    running: i64,
    title: String,
    /// What a row by project or workspace says of itself.
    part: Value,
}

/// What the meter holds since `since`, added up by one of [`BY`]. By `project` and `workspace` a row has its `name`, and in
/// `beside` what tells it from another of that name ([`Names::part`], by `places`). Each row says how
/// many of its turns reported no cost and no tokens: a sum is of what was reported, and a row with nothing
/// reported has no sum. Searches are in the sums, and are counted beside the turns, not with them.
pub fn usage(
    conn: &Connection,
    by: &str,
    since: i64,
    tz: &TimeZone,
    org: Option<&str>,
    only: Option<&Only>,
    places: &Places,
) -> Result<Vec<Value>, String> {
    if !BY.contains(&by) {
        return Err(format!(
            "by is account, org, project, workspace, item, model or day (got {by:?})"
        ));
    }
    let names = ["project", "workspace"]
        .contains(&by)
        .then(|| places.names(conn))
        .transpose()?;
    let mut sums: BTreeMap<String, Sum> = BTreeMap::new();
    let (tasks, these, projects) = told(only);
    let led = match names {
        Some(_) => ", COALESCE(t.lead_of, 0) AS lead_of",
        None => "",
    };
    let rows = db::rows(
        conn,
        &format!(
            "SELECT m.*, COALESCE(t.title, '') AS title{led} FROM {USED} m LEFT JOIN tasks t ON t.id = m.task_id \
             WHERE {COUNTED} ORDER BY m.search DESC, m.n"
        ),
        params![since, org, tasks, these, projects],
    )?;
    for r in rows {
        let text = |k: &str| r[k].as_str().unwrap_or("").to_string();
        let part = names.as_ref().map(|names| names.part(by, &r, org));
        let key = match by {
            "project" | "workspace" => part.iter().map(|(sort, _)| sort.as_str()).collect(),
            "account" => text("account"),
            "org" => text("org"),
            // The model of the turn's last answer, as its program said it: the whole turn is counted under it, also
            // when other answers of it (a fallback, a subagent's) were of another model. Empty when it said none (a
            // turn still running, or one that failed).
            "model" => text("model"),
            "item" => format!("{:>8}", r["task_id"].as_i64().unwrap_or(0)),
            _ => zoned(r["started_ts"].as_i64().unwrap_or(0), tz)?
                .strftime("%Y-%m-%d")
                .to_string(),
        };
        let sum = sums.entry(key).or_default();
        let search = r["search"] == 1;
        sum.turns += i64::from(!search);
        sum.searches[0] += i64::from(search);
        sum.title = text("title");
        sum.part = part.map_or(Value::Null, |(_, its)| its);
        // A turn that still runs is counted by what its calls have used so far; what it has not said yet is not missing.
        let running = r["state"] == "running";
        sum.running += i64::from(running && !search);
        // Nor is anything of a turn whose program never started: it used nothing.
        let nothing_missing = running || r["state"] == NOT_STARTED;
        match r["cost_usd"].as_f64() {
            Some(c) => sum.cost = Some(sum.cost.unwrap_or(0.0) + c),
            None if nothing_missing => {}
            None if search => sum.searches[1] += 1,
            None => sum.no_cost += 1,
        }
        match r["input_tokens"].as_i64() {
            Some(input) => {
                let n = |k: &str| r[k].as_i64().unwrap_or(0);
                sum.tokens = Some(sum.tokens.unwrap_or_default().plus(Tokens {
                    input,
                    output: n("output_tokens"),
                    cache_read: n("cache_read_tokens"),
                    cache_write: n("cache_write_tokens"),
                }));
            }
            None if nothing_missing => {}
            None if search => sum.searches[2] += 1,
            None => sum.no_tokens += 1,
        }
    }
    Ok(sums
        .into_iter()
        .map(|(key, s)| {
            let t = s.tokens;
            let mut row = json!({
                by: if by == "item" { json!(key.trim().parse::<i64>().unwrap_or(0)) } else { json!(key) },
                "turns": s.turns, "running": s.running,
                "cost_usd": s.cost, "turns_without_cost": s.no_cost,
                "input_tokens": t.map(|t| t.input), "output_tokens": t.map(|t| t.output),
                "cache_read_tokens": t.map(|t| t.cache_read), "cache_write_tokens": t.map(|t| t.cache_write),
                "turns_without_tokens": s.no_tokens,
                "searches": s.searches[0], "searches_without_cost": s.searches[1],
                "searches_without_tokens": s.searches[2],
            });
            if by == "item" {
                row["title"] = json!(s.title);
            }
            if let (Value::Object(its), Some(row)) = (s.part, row.as_object_mut()) {
                row.extend(its);
            }
            row
        })
        .collect())
}

/// Why what some turns since `since` used is not known, as their programs or Workroom said it, with how many turns and
/// searches of which account: those without tokens first, then those without a cost, the most first. Of one organization's
/// turns or some tasks' alone when they are given, as [`usage`].
pub fn not_known(
    conn: &Connection,
    since: i64,
    org: Option<&str>,
    only: Option<&Only>,
) -> Result<Vec<Value>, String> {
    let (tasks, these, projects) = told(only);
    let mut all = Vec::new();
    for (what, number, why) in [
        ("tokens", "input_tokens", "no_tokens"),
        ("cost", "cost_usd", "no_cost"),
    ] {
        all.extend(db::rows(
            conn,
            &format!(
                "SELECT '{what}' AS what, account, {why} AS why, SUM(search = 0) AS turns, SUM(search) AS searches \
                 FROM {USED} m WHERE {COUNTED} AND {number} IS NULL AND state NOT IN ('running', '{NOT_STARTED}') \
                 GROUP BY account, {why} ORDER BY COUNT(*) DESC, account, why"
            ),
            params![since, org, tasks, these, projects],
        )?);
    }
    Ok(all)
}

/// The organization of a task's row: the built-in one for a task with none.
pub fn org_of(task: &Value) -> String {
    task["org"]
        .as_str()
        .filter(|o| !o.is_empty())
        .unwrap_or(DEFAULT_ORG)
        .to_string()
}

// ---------------------------------------------------------------------------------------------- workroom usage

/// What stands in the table for a number no program said.
const NOT_KNOWN: &str = "not known";

fn number(v: &Value) -> String {
    match v.as_i64() {
        Some(n) => n.to_string(),
        None => NOT_KNOWN.into(),
    }
}

/// What the grouping by model is, said under its table.
pub const LAST_MODEL: &str =
    "Each turn is counted whole under the model of its last answer: a turn whose answers used more than one model \
     is not split between them.\n";

/// The rows of [`usage`] as a short table for a terminal.
pub fn usage_table(by: &str, rows: &[Value]) -> String {
    let mut lines = vec![[
        // A turn is under the model of its last answer, not split by model.
        if by == "model" { "last model" } else { by }.to_string(),
        "turns".into(),
        "cost (USD)".into(),
        "in".into(),
        "out".into(),
        "cache read".into(),
        "cache written".into(),
        "turns not known".into(),
    ]];
    for r in rows {
        let name = match (&r[by], r["title"].as_str()) {
            _ if r["name"].is_string() => match text_of(r, "beside") {
                "" => text_of(r, "name").to_string(),
                beside => format!("{} ({beside})", text_of(r, "name")),
            },
            (Value::Number(n), Some(title)) => {
                format!("{n} {}", title.chars().take(30).collect::<String>())
            }
            (v, _) => v.as_str().unwrap_or("").to_string(),
        };
        let (no_cost, no_tokens) = (
            r["turns_without_cost"].as_i64().unwrap_or(0),
            r["turns_without_tokens"].as_i64().unwrap_or(0),
        );
        let missing = match (no_cost, no_tokens) {
            (0, 0) => "-".to_string(),
            (c, 0) => format!("cost: {c}"),
            (0, t) => format!("tokens: {t}"),
            (c, t) => format!("cost: {c}, tokens: {t}"),
        };
        lines.push([
            name,
            number(&r["turns"]),
            r["cost_usd"]
                .as_f64()
                .map_or(NOT_KNOWN.into(), |c| format!("{c:.4}")),
            number(&r["input_tokens"]),
            number(&r["output_tokens"]),
            number(&r["cache_read_tokens"]),
            number(&r["cache_write_tokens"]),
            missing,
        ]);
    }
    let mut width = [0usize; 8];
    for line in &lines {
        for (w, cell) in width.iter_mut().zip(line) {
            *w = (*w).max(cell.chars().count());
        }
    }
    let mut out = String::new();
    for line in &lines {
        let cells: Vec<String> = line
            .iter()
            .zip(width)
            .enumerate()
            .map(|(i, (cell, w))| {
                if i == 0 || i == 7 {
                    format!("{cell:<w$}")
                } else {
                    format!("{cell:>w$}")
                }
            })
            .collect();
        out.push_str(cells.join("  ").trim_end());
        out.push('\n');
    }
    let sum = |key: &str| rows.iter().filter_map(|r| r[key].as_i64()).sum::<i64>();
    if sum("searches") > 0 {
        out.push_str(&format!(
            "With what {} used, not counted as turns (not known: cost of {}, tokens of {}).\n",
            how_many(0, sum("searches")),
            sum("searches_without_cost"),
            sum("searches_without_tokens")
        ));
    }
    out
}

/// So many turns and searches, in words.
fn how_many(turns: i64, searches: i64) -> String {
    let some = |n: i64, one: &str, more: &str| format!("{n} {}", if n == 1 { one } else { more });
    match (turns, searches) {
        (_, 0) => some(turns, "turn", "turns"),
        (0, _) => some(searches, "search", "searches"),
        _ => format!("{} and {}", how_many(turns, 0), how_many(0, searches)),
    }
}

/// How many turns and searches a row of [`not_known`] or of a budget's `unmeasured` is about.
fn both_of(row: &Value) -> (i64, i64) {
    let n = |key: &str| row[key].as_i64().unwrap_or(0);
    (n("turns"), n("searches"))
}

/// The rows of [`not_known`] as lines for a terminal; empty when there are none.
pub fn not_known_lines(rows: &[Value]) -> String {
    let line = |r: &Value| {
        let (turns, searches) = both_of(r);
        let (what, account) = (text_of(r, "what"), text_of(r, "account"));
        format!(
            "  {what} of {} of {account}: {}\n",
            how_many(turns, searches),
            text_of(r, "why")
        )
    };
    if rows.is_empty() {
        return String::new();
    }
    format!(
        "\nNot known, and why:\n{}",
        rows.iter().map(line).collect::<String>()
    )
}

fn text_of<'a>(row: &'a Value, key: &str) -> &'a str {
    row[key].as_str().unwrap_or("")
}

/// One line for a budget, from its [`view`].
pub fn budget_line(v: &Value) -> String {
    let id = v["id"].as_str().unwrap_or("");
    let words = v["in_words"].as_str().unwrap_or("");
    if let Some(items) = v["items"].as_array() {
        let top = items
            .first()
            .map(|i| {
                format!(
                    "; the most used is item {}: {}",
                    i["item"],
                    i["percent"]
                        .as_f64()
                        .map_or(NOT_KNOWN.into(), |p| format!("{p:.0}%"))
                )
            })
            .unwrap_or_default();
        return format!("{id}: {words}{top}");
    }
    let used = match v["percent"].as_f64() {
        Some(p) => format!("{p:.0}% used"),
        None => "cannot be measured".to_string(),
    };
    let state = match v["state"].as_str().unwrap_or("") {
        "stopped" => ", STOPPED: no turn it counts starts",
        "allowed" => ", past its limit, with turns you allowed",
        "warn" => ", past its warning",
        _ => "",
    };
    let (turns, searches) = v["unmeasured"]
        .as_array()
        .into_iter()
        .flatten()
        .map(both_of)
        .fold((0, 0), |all, one| (all.0 + one.0, all.1 + one.1));
    let missing = match (turns, searches) {
        (0, 0) => String::new(),
        (_, 0) => {
            format!("; what {turns} of its turns used is not known, so more was used than it says")
        }
        _ => format!(
            "; what {} used is not known, so more was used than it says",
            how_many(turns, searches)
        ),
    };
    let problem = v["problem"]
        .as_str()
        .map(|why| format!("; {why}"))
        .unwrap_or_default();
    format!("{id}: {words}: {used}{state}{missing}{problem}")
}
