//! Copilot CLI's plan (seen with 1.0.128): the method `account.getQuota` of the JSON-RPC its own SDK speaks to it
//! (`--headless --stdio`), which its maker calls experimental, with no prompt. Its `quotaSnapshots` holds a quota by
//! name.
//!
//! Its numbers are in "requests" by the names of their fields, and AI credits on a plan billed by use; the answer
//! does not say which. So a quota is told as a percentage, under a name that is true of both.

use super::*;

const ARGS: [&str; 3] = ["--headless", "--no-auto-update", "--stdio"];

/// The quotas shown, in their order.
const QUOTAS: [(&str, &str); 3] = [
    ("premium_interactions", "Monthly allowance"),
    ("chat", "Chat"),
    ("completions", "Completions"),
];

pub(super) fn ask(program: &Path, env: &[(&str, String)]) -> Plan {
    let body = json!({"jsonrpc": "2.0", "id": ASKED, "method": "account.getQuota", "params": {}})
        .to_string();
    let say = format!("Content-Length: {}\r\n\r\n{body}", body.len());
    in_words(program, &ARGS, env, &say, |heard| {
        framed(heard).iter().find_map(answer)
    })
}

/// The JSON of each message that has come whole, each led by its headers (`Content-Length: N`, then an empty line).
fn framed(mut heard: &[u8]) -> Vec<Value> {
    let mut all = Vec::new();
    while let Some(end) = heard.windows(4).position(|w| w == b"\r\n\r\n") {
        let length = String::from_utf8_lossy(&heard[..end])
            .lines()
            .filter_map(|l| l.split_once(':'))
            .find(|(k, _)| k.trim().eq_ignore_ascii_case("content-length"))
            .and_then(|(_, n)| n.trim().parse::<usize>().ok());
        let rest = &heard[end + 4..];
        let Some(body) = length.and_then(|n| rest.get(..n)) else {
            break;
        };
        all.extend(serde_json::from_slice::<Value>(body));
        heard = &rest[body.len()..];
    }
    all
}

fn answer(v: &Value) -> Option<Plan> {
    if v["id"] != ASKED {
        return None;
    }
    if v.get("error").is_some() {
        // Its words may name the account or a request: they are dropped.
        return Some(Plan::Failed(
            "Copilot CLI could not say how much of its plan is used".into(),
        ));
    }
    let quotas = QUOTAS
        .iter()
        .filter_map(|(key, name)| {
            let q = &v["result"]["quotaSnapshots"][*key];
            let row = quota(name, used(q)?, &q["resetDate"]);
            // Those are an editor's suggestions while a person types: no agent's turn uses one.
            Some(if *key == "completions" {
                only_for(row, None)
            } else {
                row
            })
        })
        .collect();
    Some(quotas_or(
        quotas,
        "Copilot CLI's answer holds no quota Workroom knows",
    ))
}

fn used(q: &Value) -> Option<Used> {
    let limit = &q["entitlementRequests"];
    if q["isUnlimitedEntitlement"] == true || limit.as_f64() == Some(-1.0) {
        return Some(Used::Unlimited);
    }
    if let Some(left) = amount(&q["remainingPercentage"]).filter(|p| *p <= 100.0) {
        return Some(Used::Percent(100.0 - left));
    }
    let (used, limit) = (amount(&q["usedRequests"])?, amount(limit)?);
    (limit > 0.0).then(|| Used::Percent(used / limit * 100.0))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_quotas_are_told_as_percentages() {
        let said = json!({"jsonrpc": "2.0", "id": ASKED, "result": {"quotaSnapshots": {
            "chat": {"isUnlimitedEntitlement": true, "entitlementRequests": -1, "usedRequests": 0, "remainingPercentage": 100},
            "completions": {"entitlementRequests": 50, "usedRequests": 5},
            "premium_interactions": {"isUnlimitedEntitlement": false, "entitlementRequests": 1500, "usedRequests": 600,
                "remainingPercentage": 60, "resetDate": "2031-01-01T00:00:00Z"},
            "other": {"login": "someone"}}}});
        assert_eq!(
            answer(&said),
            Some(Plan::Quotas(vec![
                json!({"name": "Monthly allowance", "used_percent": 40.0, "resets": "2031-01-01T00:00:00Z"}),
                json!({"name": "Chat", "unlimited": true}),
                json!({"name": "Completions", "used_percent": 10.0, "for": "none"}),
            ]))
        );
    }

    #[test]
    fn an_error_or_an_answer_it_cannot_read_is_a_failure_with_none_of_its_words() {
        let error = json!({"id": ASKED, "error": {"code": -32603, "message": "for someone"}});
        assert!(matches!(answer(&error), Some(Plan::Failed(why)) if !why.contains("someone")));
        let odd = json!({"id": ASKED, "result": {"quotaSnapshots": {
            "chat": {"usedRequests": "many"}, "completions": {"usedRequests": 0, "entitlementRequests": 0}}}});
        assert!(matches!(answer(&odd), Some(Plan::Failed(_))));
        assert_eq!(answer(&json!({"id": 7, "result": {}})), None);
    }

    #[test]
    fn a_message_is_read_once_it_has_come_whole() {
        let two = b"Content-Length: 7\r\n\r\n{\"a\":1}content-length: 7\r\nX: y\r\n\r\n{\"b\":2}";
        assert_eq!(framed(two), [json!({"a": 1}), json!({"b": 2})]);
        assert_eq!(framed(&two[..two.len() - 1]), [json!({"a": 1})]);
        assert!(framed(b"not framed at all").is_empty());
    }
}
