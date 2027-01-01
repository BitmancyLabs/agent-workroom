//! Claude Code as a searching program: its lines (`--output-format stream-json`, seen with 2.1.354) read into what every
//! searching program says.
//!
//! - Its `init` line names its tools, servers and plugins. Plugins of its own are always among them, `--safe-mode` or not,
//!   and say `builtin` for where they come from. Its skills, commands and helper agents are listed by name alone: nothing
//!   there tells its own from others, and none of them can do more than the tools it has.
//! - Its plan (`rate_limit_event`) comes with a model's first reply, before the question for permission.
//! - The raw answer is a message's `tool_use_result`. What the model writes afterwards is not read.
//!
//! Area: Project setup.

use super::answer::Hit;
use super::*;
use crate::budgets::Total;

const SEARCH: &str = "WebSearch";
/// The model that searches, by the name the program has for it: its smallest. It only calls the tool.
pub(super) const MODEL: &str = "haiku";

pub(super) struct Claude;

fn question(subtype: &str) -> Value {
    json!({"type": "control_request", "request_id": format!("workroom-{subtype}"), "request": {"subtype": subtype}})
}

impl Program for Claude {
    /// Its one tool, and nothing it could find by itself: no settings but the wall's, no server, no command or skill of
    /// the person's (`--safe-mode`), and no file of this conversation.
    #[rustfmt::skip]
    fn args(&self) -> &'static [&'static str] {
        &["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose",
          "--permission-prompt-tool", "stdio", "--tools", SEARCH, "--model", MODEL, "--setting-sources", "",
          "--strict-mcp-config", "--safe-mode", "--no-session-persistence"]
    }

    fn first(&self) -> Value {
        json!({"type": "user", "message": {"role": "user", "content": [{"type": "text",
            "text": "Use your WebSearch tool once, with the query: words. Then stop."}]}})
    }

    fn so_far(&self) -> Value {
        question("get_session_cost")
    }

    fn enough(&self) -> Value {
        question("interrupt")
    }

    fn said(&self, v: &Value) -> Option<Said> {
        let read = match v["type"].as_str() {
            Some("system") if v["subtype"] == "init" => Some(Said::Has {
                only_search: only_search(v),
            }),
            Some("rate_limit_event") => plan(&v["rate_limit_info"]).map(Said::Plan),
            // One that cannot be read waits for an answer that nobody can give it.
            Some("control_request") => Some(asks(v).unwrap_or(Said::AsksUnknown)),
            Some("control_response") => {
                let total = Total::of_words(v["response"]["response"]["text"].as_str()?)?;
                return Some(Said::SoFar(reported(MODEL.into(), total)));
            }
            Some("user") => return answered(v),
            Some("result") => Some(Said::Used(used(v))),
            Some(_) => return None,
            None => None,
        };
        Some(read.unwrap_or(Said::Unread))
    }

    /// The whole input is Workroom's: besides the words the tool takes a `mode`, and `extended` costs several times more.
    fn reply(&self, request: &str, words: Result<&str, &str>) -> Value {
        match words {
            Ok(words) => allow_response(request, json!({"query": words, "mode": "standard"})),
            Err(why) => deny_response(request, why),
        }
    }
}

fn only_search(v: &Value) -> bool {
    let own = |plugin: &Value| {
        let from = plugin["source"].as_str().unwrap_or("");
        plugin["path"] == "builtin" && from.ends_with("@builtin")
    };
    v["tools"] == json!([SEARCH])
        && v["mcp_servers"] == json!([])
        && v["plugins"]
            .as_array()
            .is_some_and(|all| all.iter().all(own))
}

fn plan(info: &Value) -> Option<Plan> {
    Some(Plan {
        extra: match &info["isUsingOverage"] {
            Value::Null => None,
            said => Some(said.as_bool()?),
        },
        stands: match info["status"].as_str()? {
            "allowed" => Stands::Free,
            "allowed_warning" => Stands::Near,
            "rejected" => Stands::Full,
            _ => return None,
        },
        limit: rest::limit_named(info),
    })
}

fn asks(v: &Value) -> Option<Said> {
    let request = &v["request"];
    if request["subtype"] != "can_use_tool" {
        return None;
    }
    Some(Said::Asks {
        request: v["request_id"].as_str()?.into(),
        call: request["tool_use_id"].as_str()?.into(),
        search: request["tool_name"] == SEARCH,
    })
}

/// What came of a tool. A message with none is the program's own, such as that it was interrupted.
fn answered(v: &Value) -> Option<Said> {
    let parts = v["message"]["content"].as_array();
    let result = parts.and_then(|all| all.iter().find(|p| p["type"] == "tool_result"));
    let raw = &v["tool_use_result"];
    if result.is_none() && raw.is_null() {
        return None;
    }
    let Some((result, call)) = result.and_then(|r| Some((r, r["tool_use_id"].as_str()?))) else {
        return Some(Said::Unread);
    };
    Some(Said::Answered {
        call: call.into(),
        found: if result["is_error"] == true {
            Err(FAILED)
        } else {
            found(raw)
        },
    })
}

/// `results` holds a list of titles and addresses for each search made, and the summary's words between them. A search
/// that failed has words alone ("Web search error: ...").
fn found(raw: &Value) -> Result<Answer, &'static str> {
    let text = |v: &Value| v.as_str().map(String::from).ok_or(UNREAD);
    let (mut lists, mut hits, mut summary) = (0, Vec::new(), Vec::new());
    for part in raw["results"].as_array().ok_or(UNREAD)? {
        if let Some(words) = part.as_str() {
            summary.push(words);
            continue;
        }
        lists += 1;
        for hit in part["content"].as_array().ok_or(UNREAD)? {
            hits.push(Hit {
                title: text(&hit["title"])?,
                address: text(&hit["url"])?,
                text: None,
            });
        }
    }
    if lists == 0 {
        return Err(FAILED);
    }
    Ok(Answer {
        words: text(&raw["query"])?,
        hits,
        summary: summary.join("\n\n"),
    })
}

fn used(v: &Value) -> Reported {
    let models = v["modelUsage"].as_object();
    let model = models.and_then(|m| m.keys().next().cloned());
    reported(model.unwrap_or_default(), Total::of_result(v))
}

fn reported(model: String, total: Total) -> Reported {
    let unsaid = |known: bool, what: &str| match known {
        true => String::new(),
        false => format!("the program did not say {what}"),
    };
    Reported {
        model,
        tokens: total.tokens,
        cost_usd: total.cost,
        no_cost: unsaid(total.cost.is_some(), "what it cost"),
        no_tokens: unsaid(total.tokens.is_some(), "how many tokens it used"),
    }
}

/// The lines are the program's own, 2.1.354, without ids, paths and what no test needs. `REAL` is from a search with an
/// account, its plan's numbers made up; the others are from runs against a stand-in for the model's service, which gave
/// the plan's numbers, the results and the summary.
#[cfg(test)]
mod tests {
    use super::*;

    const WORDS: &str = "python 3.14 release date";
    const FIRST: &str = r#"{"type":"system","subtype":"ui_invalidate","event":"ui.render"}"#;
    const INIT: &str = r#"{"type":"system","subtype":"init","tools":["WebSearch"],"mcp_servers":[],"model":"claude-haiku-5-5","permissionMode":"default","slash_commands":["compact","clear"],"agents":["claude","Explore"],"skills":["deep-research","dataviz"],"plugins":[{"name":"cc-plugin-sec-default","path":"builtin","source":"cc-plugin-sec-default@builtin"}]}"#;
    const CALL: &str = r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"tool_use","id":"toolu_1","name":"WebSearch","input":{"query":"model words"}}]}}"#;
    const PLAN: &str = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"allowed_warning","resetsAt":1800000000,"rateLimitType":"seven_day","utilization":0.5,"overageStatus":"rejected","isUsingOverage":false}}"#;
    const EXTRA: &str = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":1800000000,"rateLimitType":"five_hour","overageStatus":"allowed","overageResetsAt":1800000000,"isUsingOverage":true}}"#;
    const LIMIT: &str = r#"{"type":"rate_limit_event","rate_limit_info":{"status":"rejected","resetsAt":1800000000,"rateLimitType":"five_hour","overageStatus":"rejected","isUsingOverage":false}}"#;
    const ASK: &str = r#"{"type":"control_request","request_id":"r-1","request":{"subtype":"can_use_tool","tool_name":"WebSearch","display_name":"WebSearch","input":{"query":"model words"},"description":"model words","permission_suggestions":[{"type":"addRules","rules":[{"toolName":"WebSearch"}],"behavior":"allow","destination":"localSettings"}],"tool_use_id":"toolu_1"}}"#;
    const REAL: &str = r#"{"type":"user","message":{"role":"user","content":[{"tool_use_id":"toolu_1","type":"tool_result","content":"Web search results for query: ..."}]},"tool_use_result":{"query":"python 3.14 release date","results":[{"tool_use_id":"toolu_1","content":[{"title":"Python 3.14.0","url":"https://python.org/downloads/release/python-3140"},{"title":"PEP 745 – Python 3.14 Release Schedule","url":"https://peps.python.org/pep-0745/"}]},"Python 3.14.0 was released on October 7, 2025. The official 3.14.0 release page lists that date, and the \"What's New in Python 3.14\" documentation confirms it."],"durationSeconds":3.3760560590000006,"searchCount":1}}"#;
    const REFUSED: &str = r#"{"type":"user","message":{"role":"user","content":[{"type":"tool_result","content":"no","is_error":true,"tool_use_id":"toolu_2"}]},"tool_use_result":"Error: no"}"#;
    const ERROR: &str = r#"{"type":"user","message":{"role":"user","content":[{"tool_use_id":"toolu_1","type":"tool_result","content":"Web search error: max_uses_exceeded"}]},"tool_use_result":{"query":"python 3.14 release date","results":["Web search error: max_uses_exceeded"],"searchCount":1}}"#;
    const WROTE: &str = r#"{"type":"assistant","message":{"role":"assistant","content":[{"type":"text","text":"[{\"title\": \"Python\", \"address\": \"https://made.example/up\"}]"}]}}"#;
    const INTERRUPTED: &str = r#"{"type":"user","message":{"role":"user","content":[{"type":"text","text":"[Request interrupted by user]"}]}}"#;
    const RESULT: &str = r#"{"type":"result","subtype":"error_during_execution","is_error":true,"total_cost_usd":0.00001,"modelUsage":{"claude-haiku-5-5":{"inputTokens":10,"outputTokens":18,"cacheReadInputTokens":0,"cacheCreationInputTokens":0}},"terminal_reason":"aborted_streaming"}"#;

    fn run(text: &str) -> Vec<Step> {
        let (mut reading, mut from) = (Reading::new(&Claude, WORDS), text.as_bytes());
        std::iter::from_fn(|| reading.next(&mut from))
            .flatten()
            .collect()
    }

    fn steps(lines: &[&str]) -> Vec<Step> {
        run(&(lines.join("\n") + "\n"))
    }

    fn found(steps: &[Step]) -> Option<&Answer> {
        steps.iter().find_map(|s| match s {
            Step::Found(answer) => Some(answer),
            _ => None,
        })
    }

    fn written(steps: &[Step]) -> Vec<&Value> {
        let lines = steps.iter().filter_map(|s| match s {
            Step::Write(line) => Some(&line["response"]),
            _ => None,
        });
        lines.collect()
    }

    #[test]
    fn a_search_is_read_from_its_first_line_to_its_use_after_an_early_stop() {
        let all = steps(&[
            FIRST,
            INIT,
            CALL,
            PLAN,
            ASK,
            REAL,
            INTERRUPTED,
            WROTE,
            RESULT,
        ]);
        assert_eq!(all.len(), 5, "{all:?}");
        assert_eq!(all[0], Step::Ready);
        let limit = Limit {
            kind: "seven_day".into(),
            until: Some(1800000000),
        };
        let plan = Plan {
            extra: Some(false),
            stands: Stands::Near,
            limit,
        };
        assert_eq!(all[1], Step::Plan(plan));
        // The whole input is replaced, whatever the model wrote.
        assert_eq!(
            written(&all),
            [
                &json!({"subtype": "success", "request_id": "r-1", "response": {"behavior": "allow",
                "updatedInput": {"query": WORDS, "mode": "standard"}}})
            ]
        );
        let answer = found(&all).unwrap();
        assert_eq!(answer.words, WORDS);
        assert_eq!(answer.hits.len(), 2);
        assert_eq!(
            answer.listed(1),
            "Title: Python 3.14.0\nURL: https://python.org/downloads/release/python-3140\n"
        );
        assert!(answer
            .summary
            .starts_with("Python 3.14.0 was released on October 7, 2025. The"));
        let Step::Used(used) = &all[4] else {
            panic!("{all:?}")
        };
        assert_eq!(
            (used.cost_usd, used.model.as_str()),
            (Some(0.00001), "claude-haiku-5-5")
        );
        assert_eq!(used.tokens.map(|t| (t.input, t.output)), Some((10, 18)));
    }

    #[test]
    fn a_last_word_with_smaller_numbers_takes_nothing_from_what_was_known() {
        let of = |line: &str| used(&serde_json::from_str(line).unwrap());
        // Made up: a later report with more of one count, and less of the other and of the cost.
        let later = RESULT.replace(":10,", ":12,").replace(":18,", ":7,");
        let last = run::at_least(of(&later.replace("0.00001", "0")), of(RESULT));
        let tokens = last.tokens.map(|t| (t.input, t.output));
        assert_eq!((last.cost_usd, tokens), (Some(0.00001), Some((12, 18))));
    }

    #[test]
    fn an_invented_address_in_the_summary_does_not_come_through() {
        let line = REAL.replace(
            "confirms it.",
            "confirms it ([x](https://made.example/up)).",
        );
        let all = steps(&[INIT, PLAN, ASK, &line]);
        let summary = &found(&all).unwrap().summary;
        assert!(summary.ends_with("confirms it (x)."), "{summary}");
    }

    #[test]
    fn a_second_search_and_any_other_tool_are_refused() {
        let second = ASK.replace("r-1", "r-2").replace("toolu_1", "toolu_2");
        // Made up: with `--tools WebSearch` the program refuses another tool itself and never asks.
        let other = second.replace("\"WebSearch\"", "\"Bash\"");
        for (lines, yes, no) in [
            ([INIT, PLAN, ASK, &second, REFUSED, REAL], 0, 1),
            ([INIT, PLAN, &other, REFUSED, ASK, REAL], 1, 0),
        ] {
            let all = steps(&lines);
            let written = written(&all);
            assert_eq!(written.len(), 2);
            assert_eq!(written[yes]["request_id"], "r-1");
            assert_eq!(written[yes]["response"]["behavior"], "allow");
            assert_eq!(written[no]["request_id"], "r-2");
            assert_eq!(written[no]["response"]["behavior"], "deny");
            assert!(found(&all).is_some());
        }
    }

    #[test]
    fn a_request_that_is_for_no_tool_and_not_known_is_a_case_of_its_own() {
        // Made up.
        let other =
            r#"{"type":"control_request","request_id":"r-3","request":{"subtype":"other"}}"#;
        for early in [vec![other], vec![INIT, ASK, other]] {
            let all = steps(&early);
            let end = &all[all.len() - 3..];
            assert!(
                matches!(end, [Step::Stop(UNKNOWN_ASK), Step::Stuck, Step::Used(_)]),
                "{all:?}"
            );
        }
        // The answer that is there stays.
        let all = steps(&[INIT, PLAN, ASK, REAL, other]);
        assert!(matches!(
            all[3..],
            [Step::Found(_), Step::Stuck, Step::Used(_)]
        ));
    }

    #[test]
    fn anything_but_its_search_and_nothing_else_is_not_safe() {
        let plugin = r#""plugins":[{"name":"mine","path":"/x/mine","source":"mine@inline"},"#;
        for init in [
            // The server and its tool are made up; the plugin is as the program names one it was given.
            INIT.replace(
                r#""mcp_servers":[]"#,
                r#""mcp_servers":[{"name":"x","status":"connected"}]"#,
            ),
            INIT.replace(r#"["WebSearch"]"#, r#"["WebSearch","mcp__x__y"]"#),
            INIT.replace(r#"["WebSearch"]"#, "[]"),
            INIT.replace(r#""plugins":["#, plugin),
            INIT.replace(r#""plugins""#, r#""additions""#),
            INIT.replace(r#""tools""#, r#""abilities""#),
        ] {
            assert_ne!(init, INIT);
            let all = steps(&[&init, PLAN, ASK, REAL]);
            assert_eq!(all[0], Step::Stop(NOT_SAFE), "{init}");
            assert!(found(&all).is_none());
            assert!(written(&all)
                .iter()
                .all(|w| w["response"]["behavior"] == "deny"));
        }
    }

    #[test]
    fn nothing_is_searched_on_extra_use_at_a_limit_or_before_it_is_said() {
        for (plan, why) in [(EXTRA, EXTRA_USE), (LIMIT, AT_LIMIT)] {
            for lines in [[INIT, plan, ASK], [INIT, ASK, plan]] {
                let all = steps(&lines);
                assert!(all.contains(&Step::Stop(why)), "{all:?}");
                let back = |s: &Step| matches!(s, Step::Plan(p) if p.limit.until == Some(1800000000) && p.stands == Stands::Full);
                assert!(all.iter().any(back));
                let written = written(&all);
                assert_eq!(written.len(), 1);
                assert_eq!(written[0]["response"]["behavior"], "deny");
            }
        }
        // Said nowhere, or not in the line that is there (made up): no answer goes out.
        let unsaid = PLAN.replace(r#","isUsingOverage":false"#, "");
        assert_ne!(unsaid, PLAN);
        for lines in [vec![INIT, ASK], vec![INIT, &unsaid, ASK]] {
            let all = steps(&lines);
            assert!(written(&all).is_empty(), "{all:?}");
            assert!(all.contains(&Step::Stop(ENDED)));
        }
    }

    #[test]
    fn an_answer_that_is_cut_failed_or_in_another_shape_is_none_at_all() {
        let before = [INIT, PLAN, ASK].join("\n");
        for (line, why) in [
            (REAL[..REAL.len() / 2].to_string(), ENDED),
            // Whole but for its end: still cut.
            (REAL.to_string(), ENDED),
            (format!("{}\n", &REAL[..REAL.len() / 2]), UNREAD),
            (format!("{ERROR}\n"), FAILED),
            (
                format!(
                    "{}\n",
                    REAL.replace("date\",\"results", "dates\",\"results")
                ),
                OTHER_WORDS,
            ),
            // Made-up shapes of a later version.
            (format!("{}\n", REAL.replace("\"url\"", "\"link\"")), UNREAD),
            (
                format!("{}\n", REAL.replace("\"results\":[", "\"results\":[7,")),
                UNREAD,
            ),
            (
                format!("{}\n", REAL.replace("\"tool_use_result\"", "\"raw\"")),
                UNREAD,
            ),
            (
                format!("{}\n", REAL.replace("\"tool_use_id\"", "\"call\"")),
                UNREAD,
            ),
            (
                format!("{}\n", PLAN.replace("allowed_warning", "amber")),
                UNREAD,
            ),
            ("{\"kind\":\"answer\"}\n".to_string(), UNREAD),
            (
                format!("{{\"type\":\"user\",\"x\":\"{}\"}}\n", "x".repeat(1 << 20)),
                TOO_MUCH,
            ),
        ] {
            let all = run(&format!("{before}\n{line}"));
            let start: String = line.chars().take(200).collect();
            assert!(all.contains(&Step::Stop(why)), "{start}: {all:?}");
            assert!(found(&all).is_none());
            // Cut before its use was said: that is told too.
            assert!(
                matches!(all.last(), Some(Step::Used(u)) if u.cost_usd.is_none() && !u.no_cost.is_empty())
            );
        }
    }
}
