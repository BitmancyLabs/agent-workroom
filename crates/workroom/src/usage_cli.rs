//! `workroom usage`: what the meter (`budgets/`) holds, printed.

use std::process::ExitCode;

use jiff::tz::TimeZone;
use serde_json::json;

use crate::budgets::*;
use crate::db;

/// `workroom usage`: what the meter holds, as a table, and the budgets below it.
pub fn main(args: &[String]) -> ExitCode {
    let usage_line =
        "usage: workroom usage [--by account|org|project|workspace|item|model|day] [--since DAY] [--json] [--home DIR]";
    let (mut by, mut since, mut json_out, mut home) = ("account".to_string(), None, false, None);
    let mut words = crate::cmdline::Words::new(args);
    while let Some(word) = words.next() {
        match word {
            "--json" => json_out = true,
            "--by" | "--since" | "--home" => {
                let Ok(v) = words.value(word) else {
                    return crate::cmdline::usage(usage_line);
                };
                match word {
                    "--by" => by = v,
                    "--since" => since = Some(v),
                    _ => home = Some(v),
                }
            }
            _ => return crate::cmdline::usage(usage_line),
        }
    }
    let run = || -> Result<String, String> {
        let home = crate::home_folder(home)?;
        let file = crate::paths::db_file(&home);
        if !file.exists() {
            return Err(format!(
                "there is no Workroom data in {}: nothing has run yet",
                home.display()
            ));
        }
        let conn = db::open_to_read(&file).map_err(|t| crate::database::words(&t))?;
        let tz = TimeZone::system();
        let now = crate::clock::now();
        // Without `--since`: this month.
        let since = match &since {
            Some(text) => since_of(text, &tz)?,
            None => bounds(Period::Month, &tz, now)?.0,
        };
        let settings = crate::settings::Settings::load()?;
        let (orgs, workspaces) = (settings.project_orgs(), settings.project_workspaces());
        let places = Places {
            orgs: &orgs,
            workspaces: &workspaces,
        };
        let rows = usage(&conn, &by, since, &tz, None, None, &places)?;
        let not_known = not_known(&conn, since, None, None)?;
        let budgets = settings.budgets()?;
        let views = budgets
            .iter()
            .map(|b| view(&conn, b, now, &places))
            .collect::<Result<Vec<_>, _>>()?;
        if json_out {
            return Ok(format!(
                "{:#}\n",
                json!({"by": by, "since": since, "usage": rows, "not_known": not_known, "budgets": views})
            ));
        }
        let mut out = format!(
            "What the agent programs reported since {} (Workroom works out no price of its own):\n\n",
            shown(since, &tz)
        );
        if rows.is_empty() {
            out.push_str("No turn has run since then.\n");
        } else {
            out.push_str(&usage_table(&by, &rows));
            if by == "model" {
                out.push_str(LAST_MODEL);
            }
            out.push_str(&not_known_lines(&not_known));
        }
        if !views.is_empty() {
            out.push_str("\nBudgets:\n");
            for v in &views {
                out.push_str(&format!("  {}\n", budget_line(v)));
            }
        }
        Ok(out)
    };
    // Read as it is: a database this version has not opened yet may lack a column.
    let run = || {
        run().map_err(|why| match why.contains("no such ") {
            true => "the database is from an earlier version: start Workroom once, then ask again"
                .into(),
            false => why,
        })
    };
    match run() {
        Ok(text) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("workroom: {why}");
            ExitCode::FAILURE
        }
    }
}
