//! `workroom look-back`: what work that came back cost and what agents waited for, read from the database without writing to it.

use std::process::ExitCode;

use serde_json::{json, Value};

use crate::db;
use crate::task_cli::said::{dollars, lasted};
use crate::track::{marks, older, patterns, turn_times};

/// `workroom look-back`: the same answer as `GET /api/track-record?by=pattern`, in plain words or JSON.
pub fn main(args: &[String]) -> ExitCode {
    let usage = "usage: workroom look-back [--days N] [--org ORG] [--json] [--home DIR]";
    let (mut days, mut org, mut json_out, mut home) = (
        patterns::DEFAULT_DAYS,
        crate::names::DEFAULT_ORG.to_string(),
        false,
        None,
    );
    let mut words = crate::cmdline::Words::new(args);
    while let Some(word) = words.next() {
        match word {
            "--json" => json_out = true,
            "--days" | "--org" | "--home" => {
                let Ok(v) = words.value(word) else {
                    return crate::cmdline::usage(usage);
                };
                match word {
                    "--days" => match patterns::parse_days(&v) {
                        Ok(d) => days = d,
                        Err(why) => return crate::cmdline::failed("look-back", why),
                    },
                    "--org" => org = v,
                    _ => home = Some(v),
                }
            }
            _ => return crate::cmdline::usage(usage),
        }
    }
    let run = || -> Result<String, String> {
        if org != crate::names::DEFAULT_ORG {
            let root = crate::orgs::root().ok_or("no settings folder")?;
            if crate::orgs::read(&root, &org)?.is_none() {
                return Err(format!("organization {org} not found"));
            }
        }
        let home = crate::home_folder(home)?;
        let file = crate::paths::db_file(&home);
        if !file.exists() {
            return Err(format!(
                "there is no Workroom data in {}: nothing has run yet",
                home.display()
            ));
        }
        let conn = db::open_to_read(&file).map_err(|t| crate::database::words(&t))?;
        let tx = conn
            .unchecked_transaction()
            .map_err(|e| format!("database: {e}"))?;
        let counting = marks::unread(&tx)? || !older::done(&tx)?;
        let read_until = marks::read_until(&tx)?;
        let now = crate::clock::now();
        let project_orgs = crate::settings::Settings::load()?.project_orgs();
        let placed = crate::engine::placing::placed_in(&tx, &project_orgs)?;
        let downs = turn_times::record_downs(&crate::paths::record_file(&home))?;
        let ans = patterns::answer(&tx, &org, Some(days), now, counting, &downs, |id| {
            placed.of_task(id).map(str::to_string)
        })?;
        Ok(if json_out {
            format!("{ans:#}\n")
        } else {
            format_text(&ans, read_until, now, &jiff::tz::TimeZone::system())
        })
    };
    match run().map_err(|w| {
        if w.contains("no such ") {
            "the database is from an earlier version: start Workroom once, then ask again".into()
        } else {
            w
        }
    }) {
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

fn plural(n: u64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn rounded_secs(secs: i64) -> i64 {
    let secs = secs.max(0);
    if secs >= 3600 {
        ((secs + 1800) / 3600) * 3600
    } else {
        ((secs + 30) / 60) * 60
    }
}

fn worked_time(secs: i64) -> String {
    let secs = secs.max(0);
    if secs > 0 && secs < 30 {
        "under 1 min".into()
    } else {
        lasted(&json!(rounded_secs(secs)))
    }
}

fn counted_up_to(ts: i64, now: i64, tz: &jiff::tz::TimeZone) -> String {
    let at = jiff::Timestamp::from_second(ts).map(|t| t.to_zoned_datetime(tz.clone()));
    let today = jiff::Timestamp::from_second(now).map(|t| t.to_zoned_datetime(tz.clone()).date());
    match (at, today) {
        (Ok(at), Ok(today)) if at.date() == today => {
            format!("Counted up to {}.", at.strftime("%H:%M"))
        }
        (Ok(at), Ok(_)) => format!("Counted up to {}.", at.strftime("%Y-%m-%d %H:%M")),
        _ => format!("Counted up to {ts}."),
    }
}

fn label(pattern: &str) -> &str {
    match pattern {
        "check" => "after a failed check",
        "returned_by_agent" => "sent back by another agent",
        "returned_by_person" => "sent back by a person",
        other => other,
    }
}

pub(crate) fn format_text(
    ans: &Value,
    read_until: Option<i64>,
    now: i64,
    tz: &jiff::tz::TimeZone,
) -> String {
    let days = ans["days"].as_i64().unwrap_or(patterns::DEFAULT_DAYS);
    let period = if days == 1 {
        "The last day".into()
    } else {
        format!("The last {days} days")
    };
    let tasks = ans["tasks"].as_u64().unwrap_or(0);
    let counting = ans["counting"].as_bool().unwrap_or(false);
    let up_to = || match read_until {
        Some(ts) => counted_up_to(ts, now, tz),
        None => "No events have been read yet.".into(),
    };
    if tasks == 0 {
        return if counting {
            format!("{period}: nothing to show yet. {}\n", up_to())
        } else {
            format!("{period}: nothing to show.\n")
        };
    }
    let cost = if ans["usd"].is_f64() {
        dollars(&ans["usd"])
    } else {
        "cost not known".into()
    };
    let mut header = format!(
        "{period}: {}, {} of agents working, {cost}",
        plural(tasks, "task", "tasks"),
        worked_time(ans["seconds"].as_i64().unwrap_or(0))
    );
    let unsaid = ans["turns_without_cost"].as_u64().unwrap_or(0);
    if unsaid > 0 {
        header.push_str(&format!(
            " ({} {} no cost)",
            plural(unsaid, "turn", "turns"),
            if unsaid == 1 { "says" } else { "say" }
        ));
    }
    let running = ans["running_turns"].as_u64().unwrap_or(0);
    if running > 0 {
        header.push_str(&format!(
            " ({} still running, counted until now)",
            plural(running, "turn", "turns")
        ));
    }
    let rows: Vec<&Value> = ans["patterns"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["tasks"].as_u64().unwrap_or(0) > 0)
        .collect();
    let mut out = format!("{header}\n");
    if rows.is_empty() {
        out.push_str(if counting {
            "No work came back in the events read so far.\n"
        } else {
            "No work came back.\n"
        });
    } else {
        out.push_str("Work that came back:\n");
        for p in rows {
            let share = p["share_seconds"].as_f64().map_or_else(
                || "    -".into(),
                |s| format!("{:>3} %", (s * 100.0).round() as i64),
            );
            let pusd = dollars(&p["usd"]);
            out.push_str(&format!(
                "  {:<27} {:>9}  {:>7}  {:>5}  {:>9}\n",
                label(p["pattern"].as_str().unwrap_or("")),
                plural(p["tasks"].as_u64().unwrap_or(0), "task", "tasks"),
                worked_time(p["seconds"].as_i64().unwrap_or(0)),
                share,
                pusd
            ));
        }
        out.push_str("This is what doing it again took. It does not say that it could all have been saved.\n");
    }
    let without = ans["tasks_without_all_costs"].as_u64().unwrap_or(0);
    if without > 0 {
        out.push_str(&format!(
            "Dollars leave out {} whose cost is not all known.\n",
            plural(without, "task", "tasks")
        ));
    }
    if counting {
        out.push_str(&format!("{}\n", up_to()));
    }
    out.push_str(&waited_for(ans));
    out
}

/// What agents waited for; nothing where that is less than a minute.
fn waited_for(ans: &Value) -> String {
    let waits = &ans["waits"];
    let secs = |v: &Value, key: &str| v[key].as_i64().unwrap_or(0);
    let time = |v: &Value, key: &str| worked_time(secs(v, key));
    if secs(waits, "seconds") < 60 {
        return String::new();
    }
    let (waited, worked) = (time(waits, "seconds"), time(ans, "seconds"));
    let mut out = format!("What agents waited for: {waited} of the {worked}\n");
    for k in waits["kinds"].as_array().into_iter().flatten() {
        let share = k["share_seconds"].as_f64().unwrap_or(0.0) * 100.0;
        let mut line = format!(
            "  {:<23} {:>11}  {:>11}  {share:>3.0} %",
            k["kind"].as_str().unwrap_or(""),
            plural(k["calls"].as_u64().unwrap_or(0), "time ", "times"),
            time(k, "seconds"),
        );
        // Where all of it was alone, the seconds say it already.
        if k["alone_seconds"] != k["seconds"] {
            line.push_str(&format!("   alone {}", time(k, "alone_seconds")));
        }
        out.push_str(&format!("{line}\n"));
    }
    out + "A line with several commands counts for each of them, so this can add up to more than the whole.\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn what_agents_waited_for_is_told_from_a_minute_on() {
        let kind = |name: &str, calls: i64, seconds: i64, alone: i64| {
            json!({"kind": name, "calls": calls,
            "seconds": seconds, "share_seconds": seconds as f64 / 72_000.0, "alone_seconds": alone})
        };
        let kinds = [
            kind("cargo test", 210, 32_400, 18_000),
            kind("build.sh", 1, 14_400, 0),
            kind("looking at files", 900, 3600, 3600),
        ];
        let mut ans = json!({"seconds": 108_000, "waits": {"seconds": 72_000, "kinds": kinds}});
        let want = "\
What agents waited for: 20 h of the 30 h
  cargo test                210 times          9 h   45 %   alone 5 h
  build.sh                    1 time           4 h   20 %   alone 0 s
  looking at files          900 times          1 h    5 %
A line with several commands counts for each of them, so this can add up to more than the whole.
";
        assert_eq!(waited_for(&ans), want);
        ans["waits"]["seconds"] = json!(59);
        assert_eq!(waited_for(&ans), "");
    }

    #[test]
    fn formats_empty_and_summary() {
        let tz = jiff::tz::TimeZone::UTC;
        let now = 1_766_947_320; // 2025-12-28 18:42 UTC
        assert_eq!(
            format_text(
                &json!({"days": 14, "tasks": 0, "counting": false, "patterns": []}),
                None,
                now,
                &tz
            ),
            "The last 14 days: nothing to show.\n"
        );
        let text = format_text(
            &json!({
                "days": 14, "tasks": 40, "seconds": 108000, "usd": 210.0,
                "turns_without_cost": 12, "tasks_without_all_costs": 2, "running_turns": 1, "counting": true,
                "patterns": [
                    {"pattern": "check", "tasks": 9, "seconds": 10800, "share_seconds": 0.1, "usd": 19.0, "running_turns": 0},
                    {"pattern": "returned_by_agent", "tasks": 7, "seconds": 7200, "share_seconds": 0.0667, "usd": 22.0, "running_turns": 1},
                    {"pattern": "returned_by_person", "tasks": 0, "seconds": 0, "share_seconds": 0.0, "usd": null, "running_turns": 0}
                ]
            }),
            Some(now),
            now,
            &tz,
        );
        assert!(text.contains("The last 14 days: 40 tasks, 30 h of agents working, $210.00 (12 turns say no cost) (1 turn still running, counted until now)"));
        assert!(
            text.contains("after a failed check")
                && text.contains("sent back by another agent")
                && !text.contains("sent back by a person")
                && !text.contains("(includes running)")
        );
        assert!(
            text.contains("Dollars leave out 2 tasks") && text.contains("Counted up to 18:42.\n")
        );
        let earlier = format_text(
            &json!({
                "days": 14, "tasks": 2, "seconds": 5400, "usd": 1.0,
                "turns_without_cost": 0, "tasks_without_all_costs": 0, "running_turns": 0, "counting": true,
                "patterns": []
            }),
            Some(now - 86_400),
            now,
            &tz,
        );
        assert!(earlier.contains("2 h of agents working"));
        assert!(earlier.contains("No work came back in the events read so far."));
        assert!(earlier.contains("Counted up to 2025-12-27 18:42.\n"));
        let unread_none = format_text(
            &json!({"days": 14, "tasks": 0, "counting": true, "patterns": []}),
            None,
            now,
            &tz,
        );
        assert_eq!(
            unread_none,
            "The last 14 days: nothing to show yet. No events have been read yet.\n"
        );
        assert_eq!(worked_time(0), "0 s");
        assert_eq!(worked_time(1), "under 1 min");
        assert_eq!(worked_time(29), "under 1 min");
        assert_eq!(worked_time(30), "1 min");
        assert_eq!(rounded_secs(3599), 3600);
        assert_eq!(rounded_secs(5400), 7200);
        let short = format_text(
            &json!({
                "days": 14, "tasks": 1, "seconds": 12, "usd": 0.5,
                "turns_without_cost": 0, "tasks_without_all_costs": 0, "running_turns": 0, "counting": false,
                "patterns": [
                    {"pattern": "check", "tasks": 1, "seconds": 12, "share_seconds": 1.0, "usd": 0.5, "running_turns": 0}
                ]
            }),
            None,
            now,
            &tz,
        );
        assert!(short.contains("1 task, under 1 min of agents working"));
        assert!(short.contains("after a failed check") && short.contains("under 1 min  100 %"));
    }
}
