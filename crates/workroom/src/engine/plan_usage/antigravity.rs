//! Antigravity CLI's plan: `agy usage --json`, from version 1.5.22 on.
//!
//! Its quotas come in groups of models (Gemini, Claude/GPT, ...), each with its own windows (5 hours, a week), so a
//! quota's name says both ([`grouped`]). That shape is as other programs that read the command describe it; it was
//! not seen from a real program when this was written. For an answer of another shape, the reader goes by the names
//! of the fields, wherever they are ([`walk`]), and says "unknown" when it finds none. Kept: quota numbers (used,
//! limit, remaining, and the same as a share), the time a quota starts again, and its short name. Everything else,
//! such as the account, is dropped unread.

use super::super::agents_page;
use super::*;

/// The first version that has `agy usage --json`.
const SINCE: (u64, u64, u64) = (1, 5, 22);
/// The most quotas kept from one answer, and how deep the answer is read.
const MAX_QUOTAS: usize = 32;
const MAX_DEPTH: usize = 8;

pub(super) fn ask(program: &Path, version_line: Option<&str>) -> Plan {
    let (a, b, c) = SINCE;
    match version_line.and_then(version_of) {
        Some(v) if v >= SINCE => {}
        Some((x, y, z)) => {
            return Plan::Nothing(format!(
                "Antigravity CLI {x}.{y}.{z} cannot say its usage; `agy usage --json` is there from {a}.{b}.{c}"
            ))
        }
        None => {
            return Plan::Nothing(format!(
                "its version is not known; `agy usage --json` is there from {a}.{b}.{c}"
            ))
        }
    }
    match agents_page::ask(program, &["usage", "--json"], ASK_TIME, &[]) {
        Ok(answer) if answer.status.success() => parse(&answer.out),
        Ok(answer) => Plan::Failed(format!("`agy usage --json` ended with {}", answer.status)),
        Err(why) => Plan::Failed(format!("it could not be asked: {why}")),
    }
}

/// The first `N.N.N` in a program's version line.
fn version_of(line: &str) -> Option<(u64, u64, u64)> {
    line.split(|c: char| !(c.is_ascii_digit() || c == '.'))
        .find_map(|word| {
            let mut parts = word.split('.').map(|p| p.parse::<u64>().ok());
            match (parts.next()??, parts.next()??, parts.next()??) {
                v if word.split('.').count() >= 3 => Some(v),
                _ => None,
            }
        })
}

fn parse(text: &str) -> Plan {
    let Ok(v) = serde_json::from_str::<Value>(text.trim()) else {
        return Plan::Failed("its answer is not JSON".into());
    };
    let quotas = grouped(&v).unwrap_or_else(|| {
        let mut found = Vec::new();
        walk(&v, None, 0, &mut found);
        found
    });
    quotas_or(
        quotas.into_iter().take(MAX_QUOTAS).collect(),
        "its answer holds no quota numbers Workroom knows",
    )
}

/// A field's name with its case and its `_` and `-` taken out, so `resetTime`, `reset_time` and `RESET-TIME` are one.
fn plain(key: &str) -> String {
    key.chars()
        .filter(|c| *c != '_' && *c != '-')
        .flat_map(char::to_lowercase)
        .collect()
}

/// The field of an object whose [`plain`] name is `name`; null when there is none.
fn field<'a>(v: &'a Value, name: &str) -> &'a Value {
    v.as_object()
        .and_then(|map| map.iter().find(|(key, _)| plain(key) == name))
        .map_or(&Value::Null, |(_, v)| v)
}

/// The quotas of an answer in groups of models, each with its buckets, one for a window; None when the answer has no
/// groups. A bucket switched off, or that does not say how much is left, is left out.
fn grouped(v: &Value) -> Option<Vec<Value>> {
    let groups = [
        field(field(v, "command"), "data"),
        field(v, "response"),
        field(v, "summary"),
        v,
    ]
    .into_iter()
    .find_map(|place| field(place, "groups").as_array())?;
    let named = |v: &Value| {
        ["displayname", "name"]
            .iter()
            .find_map(|k| field(v, k).as_str().and_then(quota_name))
    };
    let mut quotas = Vec::new();
    for group in groups {
        let of = named(group).map(|n| {
            let short = n.len().saturating_sub(" models".len());
            match n.get(short..) {
                Some(end) if end.eq_ignore_ascii_case(" models") => n[..short].to_string(),
                _ => n,
            }
        });
        for bucket in field(group, "buckets").as_array().into_iter().flatten() {
            let left = match field(bucket, "remainingfraction") {
                Value::Null => field(field(bucket, "remaining"), "remainingfraction"),
                v => v,
            };
            let Some(left) = amount(left).filter(|f| *f <= 1.0) else {
                continue;
            };
            if *field(bucket, "disabled") == true {
                continue;
            }
            let window = field(bucket, "window")
                .as_str()
                .and_then(window_words)
                .or_else(|| named(bucket))
                .or_else(|| field(bucket, "bucketid").as_str().and_then(quota_name));
            let name = match (&of, window) {
                (Some(of), Some(window)) => format!("{of}, {window}"),
                (of, window) => window.or(of.clone()).unwrap_or_else(|| "Quota".into()),
            };
            let used = Used::Percent((1.0 - left) * 100.0);
            quotas.push(quota(&name, used, field(bucket, "resettime")));
        }
    }
    Some(quotas)
}

/// A window in words: "weekly", "5-hour". None for one not known here.
fn window_words(window: &str) -> Option<String> {
    let window = window.trim().to_lowercase();
    Some(match window.as_str() {
        "week" | "weekly" | "7d" => "weekly".into(),
        "day" | "daily" | "24h" => "daily".into(),
        "month" | "monthly" => "monthly".into(),
        w => {
            let hours: u32 = w.strip_suffix('h')?.parse().ok()?;
            format!("{hours}-hour")
        }
    })
}

/// The name a quota number is kept under, from the name of its field.
fn number_name(key: &str) -> Option<&'static str> {
    Some(match plain(key).as_str() {
        "used" | "usage" | "consumed" => "used",
        "limit" | "total" | "quota" | "max" => "limit",
        "remaining" | "left" => "remaining",
        "remainingfraction" | "fractionremaining" => "remaining_fraction",
        "usedfraction" | "fractionused" => "used_fraction",
        "remainingpercent" | "percentremaining" => "remaining_percent",
        "usedpercent" | "percentused" => "used_percent",
        _ => return None,
    })
}

/// A short name of a quota: letters, digits, spaces and `. _ - / :`, and nothing that could be an address.
fn quota_name(text: &str) -> Option<String> {
    let text = text.trim();
    let ok = !text.is_empty()
        && text.len() <= 60
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || " ._-/:".contains(c));
    ok.then(|| text.to_string())
}

/// A time a quota starts again: a number (seconds, as the program gives it) or a short text of a date and time.
fn reset_time(v: &Value) -> Option<Value> {
    match v {
        Value::Number(_) => amount(v).map(|_| v.clone()),
        Value::String(s) => {
            let ok = !s.is_empty()
                && s.len() <= 40
                && s.chars().any(|c| c.is_ascii_digit())
                && s.chars()
                    .all(|c| c.is_ascii_alphanumeric() || " :.+-".contains(c));
            ok.then(|| v.clone())
        }
        _ => None,
    }
}

/// One object of the answer as a quota, when it holds a quota number or a reset time of its own.
fn quota_of(map: &serde_json::Map<String, Value>, named: Option<&str>) -> Option<Value> {
    let mut row = serde_json::Map::new();
    for (key, v) in map {
        if let Some(name) = number_name(key) {
            if let Some(n) = amount(v) {
                row.entry(name).or_insert(json!(n));
            }
        } else if plain(key).contains("reset") {
            if let Some(time) = reset_time(v) {
                row.entry("resets").or_insert(time);
            }
        }
    }
    if row.is_empty() {
        return None;
    }
    let name = ["name", "label", "model", "window", "period", "tier", "plan"]
        .iter()
        .find_map(|k| {
            map.iter()
                .find(|(key, _)| plain(key) == *k)
                .and_then(|(_, v)| v.as_str())
                .and_then(quota_name)
        })
        .or_else(|| named.and_then(quota_name));
    if let Some(name) = name {
        row.insert("name".into(), json!(name));
    }
    Some(Value::Object(row))
}

fn walk(v: &Value, named: Option<&str>, depth: usize, out: &mut Vec<Value>) {
    if depth > MAX_DEPTH || out.len() >= MAX_QUOTAS {
        return;
    }
    match v {
        Value::Object(map) => {
            if let Some(row) = quota_of(map, named) {
                out.push(row);
            }
            for (key, inner) in map {
                walk(inner, Some(key), depth + 1, out);
            }
        }
        // The things of a list are named by the list.
        Value::Array(items) => items.iter().for_each(|i| walk(i, named, depth + 1, out)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn quotas(text: &str) -> Vec<Value> {
        match parse(text) {
            Plan::Quotas(quotas) => quotas,
            other => panic!("{text}: {other:?}"),
        }
    }

    #[test]
    fn a_version_is_the_first_three_numbers_of_the_line() {
        assert_eq!(version_of("1.5.22"), Some((1, 5, 22)));
        assert_eq!(
            version_of("agy version 1.5.22-beta (linux)"),
            Some((1, 5, 22))
        );
        assert_eq!(version_of("Antigravity CLI v1.6.0"), Some((1, 6, 0)));
        assert_eq!(version_of("9.9.9 (stand-in)"), Some((9, 9, 9)));
        assert_eq!(version_of("version 2 of 1.5"), None);
        assert_eq!(version_of(""), None);
        assert!((1, 5, 21) < SINCE && (1, 10, 0) > SINCE);
    }

    #[test]
    fn a_quota_is_named_by_its_group_and_its_window() {
        let answer = r#"{"status": "SUCCESS", "command": {"name": "usage", "data": {"description": "for someone@example.com", "groups": [
            {"display_name": "Gemini Models", "buckets": [
                {"bucket_id": "g-5h", "display_name": "Five Hour Limit", "window": "5h", "remaining_fraction": 0.63,
                 "reset_time": "2031-01-01T05:00:00Z"},
                {"bucket_id": "g-week", "window": "weekly", "remaining": {"remaining_fraction": 0.15}},
                {"bucket_id": "g-off", "window": "daily", "remaining_fraction": 0.5, "disabled": true}]},
            {"display_name": "Claude/GPT", "buckets": [
                {"bucket_id": "c-week", "window": "weekly", "remaining_fraction": 1},
                {"bucket_id": "c-new", "display_name": "Burst", "window": "sometimes", "remaining_fraction": 0},
                {"bucket_id": "c-unknown", "window": "monthly", "reset_time": "2031-01-01T00:00:00Z"}]}]}}}"#;
        assert_eq!(
            quotas(answer),
            [
                json!({"name": "Gemini, 5-hour", "used_percent": 37.0, "resets": "2031-01-01T05:00:00Z"}),
                json!({"name": "Gemini, weekly", "used_percent": 85.0}),
                json!({"name": "Claude/GPT, weekly", "used_percent": 0.0}),
                json!({"name": "Claude/GPT, Burst", "used_percent": 100.0}),
            ]
        );
        // The same under other places and spellings; names that may be an address are not shown.
        let camel = r#"{"response": {"groups": [{"displayName": "someone@example.com",
            "buckets": [{"bucketId": "b", "window": "weekly", "remainingFraction": 0.5}]}]}}"#;
        assert_eq!(
            quotas(camel),
            [json!({"name": "weekly", "used_percent": 50.0})]
        );
        // Groups that say nothing of what is left are no numbers.
        let empty = r#"{"groups": [{"name": "Gemini", "buckets": [{"bucket_id": "b"}]}]}"#;
        assert!(matches!(parse(empty), Plan::Failed(_)));
    }

    /// Sample answers of other shapes, written for these tests.
    #[test]
    fn of_another_shape_only_quota_numbers_reset_times_and_names_are_kept() {
        let answer = r#"{
            "account": {"email": "someone@example.com", "id": "acct-123"},
            "plan": {"name": "Pro", "token": "made-up-token"},
            "quotas": [
                {"model": "gemini-3-pro", "used": 120, "limit": 500, "remaining": 380,
                 "resetTime": "2031-01-01T00:00:00Z", "note": "someone@example.com"},
                {"name": "someone@example.com", "remainingFraction": 0.25, "reset_at": 1924992000}
            ]
        }"#;
        let kept = quotas(answer);
        assert_eq!(
            kept,
            [
                json!({"name": "gemini-3-pro", "used": 120.0, "limit": 500.0, "remaining": 380.0,
                 "resets": "2031-01-01T00:00:00Z"}),
                json!({"name": "quotas", "remaining_fraction": 0.25, "resets": 1924992000}),
            ]
        );
        let text = json!(kept).to_string();
        for dropped in ["someone", "acct-123", "made-up-token", "Pro"] {
            assert!(!text.contains(dropped), "{dropped} is kept: {text}");
        }
        // Quotas by name, numbers under other spellings.
        assert_eq!(
            quotas(
                r#"{"usage": {"weekly": {"percent_used": 40, "resetsAt": "2031-01-08 00:00"},
                              "daily": {"Used": 3, "Max": 10}}}"#,
            ),
            [
                json!({"name": "daily", "used": 3.0, "limit": 10.0}),
                json!({"name": "weekly", "used_percent": 40.0, "resets": "2031-01-08 00:00"}),
            ]
        );
    }

    #[test]
    fn an_answer_with_nothing_known_in_it_is_unknown_not_a_guess() {
        for text in [
            "",
            "not json",
            "[]",
            "{}",
            r#"{"email": "someone@example.com"}"#,
            r#"{"used": "a lot", "limit": null, "remaining": -1, "reset": {"at": true}}"#,
            r#"{"resetTime": "<script>alert(1)</script>"}"#,
        ] {
            match parse(text) {
                Plan::Failed(why) => assert!(!why.contains("someone"), "{why}"),
                other => panic!("{text}: {other:?}"),
            }
        }
        // A very deep or very long answer is read only so far.
        let deep = format!("{}{{\"used\": 1}}{}", "[".repeat(40), "]".repeat(40));
        assert!(matches!(parse(&deep), Plan::Failed(_)));
        let many: Vec<Value> = (0..200).map(|n| json!({"used": n})).collect();
        assert_eq!(quotas(&json!(many).to_string()).len(), MAX_QUOTAS);
    }

    #[test]
    fn an_old_version_is_not_asked() {
        // The program named here is never run: the version alone decides.
        let none = Path::new("/nonexistent/agy");
        assert!(
            matches!(ask(none, Some("1.5.21")), Plan::Nothing(why) if why.contains("from 1.5.22"))
        );
        assert!(matches!(ask(none, None), Plan::Nothing(_)));
        assert!(
            matches!(ask(none, Some("1.5.22")), Plan::Failed(why) if why.contains("could not be asked"))
        );
    }
}
