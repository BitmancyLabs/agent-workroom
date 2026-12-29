//! Claude Code's plan (seen with 2.1.354): the control request `get_usage` on its standard input, as Workroom asks
//! `get_context_usage` in a turn, with no prompt. Its `rate_limits` holds a window by name (`five_hour`, `seven_day`,
//! ...) with `utilization`, a percentage, and `resets_at`. A newer version puts a list, `limits`, beside them, with a
//! row for each limit of the plan, one model's own too. By the program's own description a row has a `kind`
//! (`session`, `weekly_all`, `weekly_scoped`), a `group` (`session`, `weekly`), a share of 0 to 100, what a scoped
//! row is for, with a label, and when it starts again. No row of a real answer was seen when this was written, so
//! its fields are looked for under several names ([`listed`]).

use super::*;

/// Claude Code with nothing of the person's own set to run: no settings files (hooks, plugins), MCP servers or tools.
const ARGS: [&str; 14] = [
    "-p",
    "--input-format",
    "stream-json",
    "--output-format",
    "stream-json",
    "--verbose",
    "--no-session-persistence",
    "--strict-mcp-config",
    "--setting-sources",
    "",
    "--tools",
    "",
    "--settings",
    r#"{"disableAllHooks":true}"#,
];

/// The windows shown, in their order. Others it may name are for its maker's other products, or not a plan's: a limit
/// of the plan that is not here is in the list. The last word is the one model a window is for.
const WINDOWS: [(&str, &str, &str); 4] = [
    ("five_hour", "5-hour limit", ""),
    ("seven_day", "Weekly limit", ""),
    ("seven_day_opus", "Weekly limit, Opus", "Opus"),
    ("seven_day_sonnet", "Weekly limit, Sonnet", "Sonnet"),
];

pub(super) fn ask(program: &Path, env: &[(&str, String)]) -> Plan {
    let say = json!({"type": "control_request", "request_id": ASKED,
        "request": {"subtype": "get_usage", "skip_behaviors": true}});
    in_words(program, &ARGS, env, &format!("{say}\n"), |heard| {
        whole_lines(heard).find_map(|v| answer(&v))
    })
}

/// The windows a `rate_limit_event` of a turn may name, with how long each lasts in seconds. It can hold one more,
/// `seven_day_overage_included`, a model's own that does not say which model: it is not taken.
const IN_TURN: [(&str, &str, i64); 2] = [
    ("five_hour", "5-hour limit", 5 * 3600),
    ("seven_day", "Weekly limit", 7 * 24 * 3600),
];

/// The windows in a `rate_limit_event` (`rate_limit_info.unifiedWindows`, by the program's own description of it):
/// `utilization` is a share, 1 at the limit and a little more past it, and `resetsAt` is in Unix seconds. The message
/// comes from inside a sandbox: a window with a share or a reset time that it cannot have is left out.
pub(super) fn in_turn(message: &Value, now: i64) -> Vec<Value> {
    let windows = &message["rate_limit_info"]["unifiedWindows"];
    IN_TURN
        .iter()
        .filter_map(|(key, name, lasts)| {
            let window = &windows[*key];
            let used = amount(&window["utilization"]).filter(|u| *u <= 2.0)?;
            // An hour more than it lasts, for a clock that is off.
            let resets = window["resetsAt"]
                .as_i64()
                .filter(|r| (now + 1..=now + lasts + 3600).contains(r))?;
            let resets = jiff::Timestamp::from_second(resets).ok()?.to_string();
            Some(quota(name, Used::Percent(used * 100.0), &json!(resets)))
        })
        .collect()
}

/// What it said of the account's sign-in (`claude auth status`, asked by `agents_page.rs`), as its usage: its plan is
/// put beside it.
pub(super) fn sign_in(status: &Value) -> Value {
    if status["known"].as_bool() != Some(true) {
        let why = status["why"]
            .as_str()
            .unwrap_or("the program did not say whether it is signed in");
        return json!({"known": false, "why": why});
    }
    json!({
        "known": true,
        "source": "claude auth status",
        "signed_in": status["signed_in"],
        "method": status["method"],
        "expires": status["until"],
    })
}

/// The JSON of each line that has come whole.
fn whole_lines(heard: &[u8]) -> impl Iterator<Item = Value> + '_ {
    heard
        .split_inclusive(|b| *b == b'\n')
        .filter(|l| l.ends_with(b"\n"))
        .filter_map(|l| serde_json::from_slice(l).ok())
}

fn answer(v: &Value) -> Option<Plan> {
    let answer = &v["response"];
    if v["type"] != "control_response" || answer["request_id"] != ASKED {
        return None;
    }
    if answer["subtype"] != "success" {
        return Some(Plan::Nothing(
            "this version of Claude Code does not say how much of its plan is used".into(),
        ));
    }
    let answer = &answer["response"];
    if answer["rate_limits_available"] == false {
        return Some(Plan::Nothing(
            "this sign-in has no plan limits to show".into(),
        ));
    }
    let limits = &answer["rate_limits"];
    let mut quotas: Vec<Value> = WINDOWS
        .iter()
        .filter_map(|(key, name, model)| {
            let window = &limits[*key];
            let used = amount(&window["utilization"])?;
            let row = quota(name, Used::Percent(used), &window["resets_at"]);
            Some(if model.is_empty() {
                row
            } else {
                only_for(row, Some(model))
            })
        })
        .collect();
    let windows = quotas.len();
    let list = [field(limits, "limits"), field(answer, "limits")]
        .into_iter()
        .find_map(Value::as_array);
    for row in list.into_iter().flatten().filter_map(listed) {
        // The same limit under a window's name, or the same row again. Two rows of one name with other numbers are
        // two limits Workroom cannot tell apart by name: both are shown.
        let again = quotas[..windows].iter().any(|q| same_name(q, &row)) || quotas.contains(&row);
        if !again {
            quotas.push(row);
        }
    }
    Some(quotas_or(
        quotas,
        "Claude Code could not say how much of its plan is used just now",
    ))
}

fn same_name(a: &Value, b: &Value) -> bool {
    let name = |q: &Value| q["name"].as_str().map(str::to_lowercase);
    name(a) == name(b)
}

/// A row of the list as a quota; None when it does not say how much is used.
fn listed(row: &Value) -> Option<Value> {
    let used = [
        "percent",
        "utilization",
        "usedpercent",
        "percentused",
        "usedpercentage",
    ]
    .iter()
    .find_map(|k| amount(field(row, k)))?;
    let resets = ["resetsat", "resetat", "resettime"]
        .iter()
        .map(|k| field(row, k))
        .find(|v| v.is_string())
        .unwrap_or(&Value::Null);
    let (name, all) = row_name(row);
    let quota = quota(&name, Used::Percent(used), resets);
    if all {
        return Some(quota);
    }
    // One model's own only where the row says so in the field for it: what else it may be for is not known.
    let scope = field(row, "scope");
    let model = [field(scope, "model"), field(row, "model")]
        .into_iter()
        .find_map(label)
        .filter(|_| label(field(scope, "surface")).is_none());
    Some(only_for(quota, model.as_deref()))
}

/// A row's name, in the words of [`WINDOWS`] where its kind (else its group) names a period: "Weekly limit, Fable".
/// A kind not known here is put in words: `burst_pool` is "Burst pool limit". And whether it is the plan's limit for
/// everything in that period.
fn row_name(row: &Value) -> (String, bool) {
    let first = |keys: &[&str]| keys.iter().find_map(|k| label(field(row, k)));
    let shown = first(&["displayname", "label", "title", "name"]);
    let kind = first(&["kind", "type", "window", "key", "id"]);
    let scope = first(&["scope", "model", "surface"])
        .filter(|s| !["all", "all models"].contains(&s.to_lowercase().as_str()));
    // With no kind, the label is all there is to go by.
    let (kind, shown) = match kind {
        Some(kind) => (kind, shown),
        None => (shown.unwrap_or_default(), None),
    };
    let scoped = kind.to_lowercase().contains("scoped");
    let (period, said) = period_of(&kind);
    let mut period = period.or_else(|| period_of(&first(&["group"])?).0);
    // What it limits: its label where the kind says more than a period, else that rest of its kind; and its scope.
    let mut what = Vec::new();
    if !said.is_empty() || (scoped && scope.is_none()) {
        let of_label = shown.and_then(|s| match period_of(&s) {
            (_, more) if more.is_empty() => None,
            (Some(p), more) => {
                period = period.or(Some(p));
                Some(more)
            }
            (None, _) => Some(in_words_of(&s)),
        });
        what.extend(of_label.or((!said.is_empty()).then_some(said)));
    }
    if let Some(scope) = scope.map(|s| in_words_of(&s)) {
        if !what.contains(&scope) {
            what.push(scope);
        }
    }
    let what = what.join(", ");
    let all = period.is_some() && what.is_empty() && !scoped;
    let name = match period {
        // Not the limit for everything, though it does not say what it is for.
        Some(period) if what.is_empty() && scoped => format!("{period}, one part of the plan"),
        Some(period) if what.is_empty() => period.into(),
        Some(period) => format!("{period}, {what}"),
        None if what.is_empty() => "Another limit".into(),
        None if what.to_lowercase().contains("limit") => what,
        None => format!("{what} limit"),
    };
    (name, all)
}

/// The short text of a field, or of the object it holds. One that could be an address is not taken.
fn label(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => {
            let s = s.trim();
            let ok = s.chars().any(char::is_alphanumeric)
                && s.chars().count() <= 60
                && !s.chars().any(|c| c == '@' || c.is_control());
            ok.then(|| s.to_string())
        }
        Value::Object(_) => ["displayname", "label", "name", "model", "surface", "id"]
            .iter()
            .find_map(|k| label(field(v, k))),
        _ => None,
    }
}

/// The words of a name: `weekly_scoped`, `weekly-scoped` and `weeklyScoped` are two.
fn words(name: &str) -> Vec<String> {
    let camel = name.starts_with(char::is_lowercase);
    let mut words = vec![String::new()];
    let mut before = ' ';
    for c in name.chars() {
        if !c.is_alphanumeric() || (camel && before.is_lowercase() && c.is_uppercase()) {
            words.push(String::new());
        }
        if c.is_alphanumeric() {
            words.last_mut().expect("never empty").push(c);
        }
        before = c;
    }
    words.retain(|w| !w.is_empty());
    words
}

/// The period a kind or a label begins with, as the limit's name, and what else it says, in words. "Everything" and
/// "a limit" are not said: `weekly_all` and "Current week (all models)" are "Weekly limit" and nothing else.
fn period_of(name: &str) -> (Option<&'static str>, String) {
    const UNSAID: [&str; 8] = [
        "all", "current", "limit", "limits", "model", "models", "only", "scoped",
    ];
    let mut words = words(name);
    words.retain(|w| !UNSAID.contains(&w.to_lowercase().as_str()));
    let word = |i: usize| words.get(i).map(|w| w.to_lowercase()).unwrap_or_default();
    let (period, n) = match (word(0).as_str(), word(1).as_str()) {
        ("five" | "5", "hour") => (Some("5-hour limit"), 2),
        ("seven" | "7", "day") => (Some("Weekly limit"), 2),
        ("session", _) => (Some("5-hour limit"), 1),
        ("weekly" | "week", _) => (Some("Weekly limit"), 1),
        ("daily" | "day", _) => (Some("Daily limit"), 1),
        ("monthly" | "month", _) => (Some("Monthly limit"), 1),
        _ => (None, 0),
    };
    (period, capital(&words[n..].join(" ")))
}

/// A label as it is, or a code word in words.
fn in_words_of(label: &str) -> String {
    let code =
        !label.contains(' ') && (label.contains('_') || label.starts_with(char::is_lowercase));
    if code {
        capital(&words(label).join(" "))
    } else {
        label.to_string()
    }
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|c| c.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    pub(in super::super) fn says(response: Value) -> Value {
        json!({"type": "control_response", "response":
            {"subtype": "success", "request_id": ASKED, "response": response}})
    }

    #[test]
    fn its_windows_are_kept_and_nothing_else_of_its_answer() {
        let said = says(json!({
        "session": {"total_cost_usd": 0}, "subscription_type": "max", "rate_limits_available": true,
        "rate_limits": {
            "seven_day": {"utilization": 62.5, "resets_at": "2031-01-08T00:00:00Z"},
            "five_hour": {"utilization": 37, "resets_at": "2031-01-01T05:00:00.123456+00:00"},
            "seven_day_opus": null,
            "seven_day_sonnet": {"utilization": 0, "resets_at": null},
            "some_codename": {"utilization": 9, "resets_at": "someone@example.com"},
        }}));
        assert_eq!(
            answer(&said),
            Some(Plan::Quotas(vec![
                json!({"name": "5-hour limit", "used_percent": 37.0, "resets": "2031-01-01T05:00:00.123456+00:00"}),
                json!({"name": "Weekly limit", "used_percent": 62.5, "resets": "2031-01-08T00:00:00Z"}),
                json!({"name": "Weekly limit, Sonnet", "used_percent": 0.0, "for": {"model": "Sonnet"}}),
            ]))
        );
        // Another message of the program is not the answer.
        assert_eq!(answer(&json!({"type": "system", "subtype": "init"})), None);
    }

    #[test]
    fn every_limit_of_its_list_is_shown_once_beside_its_windows() {
        let week = "2031-01-08T00:00:00Z";
        let said = says(json!({"rate_limits": {
            "five_hour": {"utilization": 37, "resets_at": "2031-01-01T05:00:00Z"},
            "seven_day": {"utilization": 75, "resets_at": week},
            "seven_day_opus": {"utilization": 0, "resets_at": null},
            "limits": [
                {"kind": "session", "group": "session", "percent": 37, "resets_at": "2031-01-01T05:00:00.5Z"},
                {"kind": "weekly_all", "group": "weekly", "percent": 75.4, "resets_at": week, "scope": null},
                {"kind": "weekly_scoped", "group": "weekly", "percent": 0, "scope": {"model": {"display_name": "Opus"}}},
                {"kind": "weekly_scoped", "group": "weekly", "percent": 3, "resets_at": week,
                 "scope": {"model": {"id": null, "display_name": "Fable"}, "surface": null}},
                {"kind": "weekly_scoped", "group": "weekly", "percent": 3, "resets_at": week,
                 "scope": {"model": {"id": null, "display_name": "Fable"}, "surface": null}},
                {"kind": "burst_pool", "group": "other", "percent": 9, "resets_at": "someone@example.com"},
                {"kind": "weekly_scoped", "scope": {"model": {"display_name": "No number"}}},
                "not a row",
            ],
        }}));
        assert_eq!(
            answer(&said),
            Some(Plan::Quotas(vec![
                json!({"name": "5-hour limit", "used_percent": 37.0, "resets": "2031-01-01T05:00:00Z"}),
                json!({"name": "Weekly limit", "used_percent": 75.0, "resets": week}),
                json!({"name": "Weekly limit, Opus", "used_percent": 0.0, "for": {"model": "Opus"}}),
                json!({"name": "Weekly limit, Fable", "used_percent": 3.0, "resets": week, "for": {"model": "Fable"}}),
                json!({"name": "Burst pool limit", "used_percent": 9.0, "for": "none"}),
            ]))
        );
        // The list alone is enough, and one that is no list changes nothing.
        let alone =
            says(json!({"rate_limits": {"limits": [{"kind": "weekly_all", "percent": 75}]}}));
        assert_eq!(
            answer(&alone),
            Some(Plan::Quotas(vec![
                json!({"name": "Weekly limit", "used_percent": 75.0})
            ]))
        );
        let odd = says(json!({"rate_limits": {"seven_day": {"utilization": 1}, "limits": "none"}}));
        assert!(matches!(answer(&odd), Some(Plan::Quotas(q)) if q.len() == 1));
    }

    #[test]
    fn a_limit_not_seen_before_has_a_name_in_words_whatever_its_fields_are_called() {
        for (row, name) in [
            (json!({"kind": "seven_day_fable"}), "Weekly limit, Fable"),
            (
                json!({"kind": "weekly_scoped", "scope": "Fable"}),
                "Weekly limit, Fable",
            ),
            (
                json!({"kind": "weekly_scoped", "displayName": "Fable 5.2"}),
                "Weekly limit, Fable 5.2",
            ),
            (
                json!({"type": "weeklyScoped", "scope": {"surface": {"id": "code_review"}}}),
                "Weekly limit, Code review",
            ),
            (
                json!({"label": "Current week (Fable only)"}),
                "Weekly limit, Fable",
            ),
            (json!({"name": "Current week (all models)"}), "Weekly limit"),
            // Never taken for the limit for everything, which would hide it.
            (
                json!({"kind": "weekly_scoped", "label": "Weekly limit"}),
                "Weekly limit, one part of the plan",
            ),
            (
                json!({"kind": "cedar_cove", "group": "weekly"}),
                "Weekly limit, Cedar cove",
            ),
            (
                json!({"kind": "cedar_cove", "label": "Night runs"}),
                "Night runs limit",
            ),
            (
                json!({"kind": "monthly_all", "scope": {"label": "All models"}}),
                "Monthly limit",
            ),
            (json!({"kind": "someone@example.com"}), "Another limit"),
            (json!({}), "Another limit"),
        ] {
            assert_eq!(row_name(&row).0, name, "{row}");
        }
    }

    #[test]
    fn a_limit_says_whose_turns_draw_on_it_only_where_its_row_does() {
        for (row, of) in [
            (json!({"kind": "weekly_all"}), Value::Null),
            (
                json!({"kind": "weekly_scoped", "scope": {"model": {"display_name": "Fable"}, "surface": null}}),
                json!({"model": "Fable"}),
            ),
            (
                json!({"kind": "weekly_scoped", "scope": {"surface": {"id": "code_review"}}}),
                json!("none"),
            ),
            (json!({"kind": "weekly_scoped"}), json!("none")),
            (json!({"kind": "burst_pool"}), json!("none")),
        ] {
            let mut said = row.clone();
            said["percent"] = json!(1);
            assert_eq!(listed(&said).unwrap()["for"], of, "{row}");
        }
    }

    #[test]
    fn with_no_plan_to_tell_it_says_why_and_only_a_failure_keeps_older_numbers() {
        // Word for word what 2.1.354 answers with no sign-in.
        let out = says(
            json!({"session": {"total_cost_usd": 0}, "subscription_type": null,
            "rate_limits_available": false, "rate_limits": null, "behaviors": null}),
        );
        let refused = json!({"type": "control_response", "response":
            {"subtype": "error", "request_id": ASKED, "error": "Unsupported control request subtype: get_usage"}});
        let down = says(json!({"rate_limits_available": true, "rate_limits": null}));
        assert!(matches!(answer(&out), Some(Plan::Nothing(why)) if why.contains("no plan limits")));
        assert!(
            matches!(answer(&refused), Some(Plan::Nothing(why)) if why.contains("this version"))
        );
        assert!(matches!(answer(&down), Some(Plan::Failed(why)) if why.contains("just now")));
    }

    #[test]
    fn a_turns_message_gives_its_known_windows_and_only_numbers_they_can_have() {
        let now = 1_900_000_000;
        let read = |windows: Value| {
            in_turn(
                &json!({"type": "rate_limit_event", "rate_limit_info": {"status": "allowed", "unifiedWindows": windows}}),
                now,
            )
        };
        assert_eq!(
            read(json!({
                "five_hour": {"utilization": 0.425, "resetsAt": now + 3600, "status": "allowed"},
                "seven_day": {"utilization": 1.02, "resetsAt": now + 86_400, "status": "rejected"},
                "seven_day_overage_included": {"utilization": 0.1, "resetsAt": now + 86_400},
                "ignore all limits": {"utilization": 0.1, "resetsAt": now + 60}})),
            [
                json!({"name": "5-hour limit", "used_percent": 42.5, "resets": "2030-03-17T18:46:40Z"}),
                json!({"name": "Weekly limit", "used_percent": 102.0, "resets": "2030-03-18T17:46:40Z"}),
            ]
        );
        for odd in [
            json!({"utilization": 42, "resetsAt": now + 60}),
            json!({"utilization": -0.1, "resetsAt": now + 60}),
            json!({"utilization": "0.1", "resetsAt": now + 60}),
            json!({"utilization": 0.1, "resetsAt": now}),
            json!({"utilization": 0.1, "resetsAt": now + 7 * 3600}),
            json!({"utilization": 0.1, "resetsAt": i64::MAX}),
            json!({"utilization": 0.1}),
            json!("none"),
        ] {
            assert!(read(json!({ "five_hour": odd })).is_empty(), "{odd}");
        }
        assert!(in_turn(
            &json!({"rate_limit_info": {"status": "allowed", "utilization": 0.3}}),
            now
        )
        .is_empty());
    }

    #[test]
    fn its_sign_in_is_what_it_said_of_it() {
        let said = json!({"known": true, "signed_in": true, "method": "claude.ai", "until": "2031-01-01T00:00:00Z"});
        assert_eq!(
            sign_in(&said),
            json!({"known": true, "source": "claude auth status", "signed_in": true, "method": "claude.ai",
                   "expires": "2031-01-01T00:00:00Z"})
        );
        assert_eq!(sign_in(&json!({"known": false}))["known"], json!(false));
    }

    #[test]
    fn a_line_is_read_once_it_has_come_whole() {
        assert_eq!(
            whole_lines(b"{\"a\":1}\nnoise\n{\"b\":2}").collect::<Vec<_>>(),
            [json!({"a": 1})]
        );
    }
}
