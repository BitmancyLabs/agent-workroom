//! Claude Code's plan (seen with 2.1.354): the control request `get_usage` on its standard input, as Workroom asks
//! `get_context_usage` in a turn, with no prompt. Its `rate_limits` holds a window by name (`five_hour`, `seven_day`,
//! ...) with `utilization`, a percentage, and `resets_at`.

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

/// The windows shown, in their order. Others it may name are for its maker's other products, or not a plan's.
const WINDOWS: [(&str, &str); 4] = [
    ("five_hour", "5-hour limit"),
    ("seven_day", "Weekly limit"),
    ("seven_day_opus", "Weekly limit, Opus"),
    ("seven_day_sonnet", "Weekly limit, Sonnet"),
];

pub(super) fn ask(program: &Path, env: &[(&str, String)]) -> Plan {
    let say = json!({"type": "control_request", "request_id": ASKED,
        "request": {"subtype": "get_usage", "skip_behaviors": true}});
    in_words(program, &ARGS, env, &format!("{say}\n"), |heard| {
        whole_lines(heard).find_map(|v| answer(&v))
    })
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
    let quotas: Vec<Value> = WINDOWS
        .iter()
        .filter_map(|(key, name)| {
            let window = &limits[*key];
            let used = amount(&window["utilization"])?;
            Some(quota(name, Used::Percent(used), &window["resets_at"]))
        })
        .collect();
    Some(quotas_or(
        quotas,
        "Claude Code could not say how much of its plan is used just now",
    ))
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
                json!({"name": "Weekly limit, Sonnet", "used_percent": 0.0}),
            ]))
        );
        // Another message of the program is not the answer.
        assert_eq!(answer(&json!({"type": "system", "subtype": "init"})), None);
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
