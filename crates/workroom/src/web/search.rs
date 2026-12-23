//! A search of the web, sent to the one service the person chose (`web.search`) and to no other: when it refuses or
//! cannot be reached, that is what is said, with its own words.
//!
//! - Exa and Parallel answer on a public MCP server each, over HTTPS, with no key. They are asked as an MCP client
//!   asks (streamable HTTP): `initialize`, `notifications/initialized`, one `tools/call`. Nothing of the person, the
//!   task or this machine is sent, only the words of the search and how many results.
//!   When one of the three gets no answer in its time ([`TIMES`]), the whole search is made once more, with the same
//!   service. An answer of any kind, a refusal too, is never asked for again.
//! - SearXNG is the person's own server, at the address they typed (`web.searxng`), asked for its JSON, once.

use proxy::{Web, WebAddress, WebAnswer, WebAsk, WEB_TIME};
use serde_json::{json, Value};
use std::time::{Duration, Instant};

const EXA: &str = "https://mcp.exa.ai/mcp";
const PARALLEL: &str = "https://mcp.parallel.ai/mcp";
/// The MCP version spoken to both.
const PROTOCOL: &str = "2025-06-18";
/// The most of one result's text, where the service gives each result apart.
const MOST_OF_ONE: usize = 1500;
/// Parallel takes a query of about this many characters; the whole search goes with it as the objective.
const PARALLEL_QUERY: usize = 200;

/// How long each request of a search with a hosted service may take.
#[derive(Debug, Clone, Copy)]
pub struct Times {
    pub hello: Duration,
    pub ready: Duration,
    pub call: Duration,
}

/// Each usually takes under half a second; the search itself is given the most, for it is where the work is. Two whole
/// tries take 30 seconds at most.
pub const TIMES: Times = Times {
    hello: Duration::from_secs(4),
    ready: Duration::from_secs(3),
    call: Duration::from_secs(8),
};

/// Why a search gave nothing.
#[derive(Debug, Default)]
pub struct Failed {
    /// In plain words, for the agent and the person.
    pub why: String,
    /// What more there is to know: which request it was, or a service's own words. Empty when there is nothing.
    pub details: String,
    /// No answer came in time.
    stalled: bool,
}

impl From<String> for Failed {
    fn from(why: String) -> Failed {
        Failed {
            why,
            ..Failed::default()
        }
    }
}

/// Where searches go.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Service {
    Exa,
    Parallel,
    /// The person's own server, at this address.
    Searxng(WebAddress),
}

impl Service {
    /// The service and the place its searches go to, as the person is told: `Exa (mcp.exa.ai)`.
    pub fn said(&self) -> String {
        match self {
            Service::Exa => "Exa (mcp.exa.ai)".into(),
            Service::Parallel => "Parallel (mcp.parallel.ai)".into(),
            Service::Searxng(at) => format!("your own SearXNG server ({})", at.authority()),
        }
    }
}

/// The address of the person's own SearXNG server, as they typed it. It may be on this machine or their network.
pub fn own_address(text: &str) -> Result<WebAddress, String> {
    let at = WebAddress::parse(text)?;
    if at.has_query() {
        return Err("give the server's address alone, without a ? and what follows it".into());
    }
    Ok(at)
}

/// Search the web for `query` with `service`: the results as text, or why there are none. When a hosted service gives no
/// answer in time, the same search is made once more, unless `go_on` says that it is wanted no longer.
pub fn search(
    web: &Web,
    service: &Service,
    query: &str,
    results: usize,
    times: &Times,
    go_on: &dyn Fn() -> bool,
) -> Result<String, Failed> {
    let first = match once(web, service, query, results, times) {
        Err(first) if first.stalled && go_on() => first,
        done => return done,
    };
    once(web, service, query, results, times).map_err(|mut second| {
        if second.stalled {
            second.why = format!(
                "{} did not answer. The search was tried twice",
                service.said()
            );
        }
        let last = if second.details.is_empty() {
            &second.why
        } else {
            &second.details
        };
        second.details = format!("First try: {}\nSecond try: {last}", first.details);
        second
    })
}

/// One try of a search.
fn once(
    web: &Web,
    service: &Service,
    query: &str,
    results: usize,
    times: &Times,
) -> Result<String, Failed> {
    match service {
        Service::Exa => {
            let args = json!({"query": query, "objective": query, "numResults": results});
            let result = call(web, service, EXA, "web_search_exa", args, times)?;
            Ok(words_of(&result))
        }
        Service::Parallel => {
            let (short, _) = super::start_of(query, PARALLEL_QUERY);
            let args = json!({"objective": query, "search_queries": [short]});
            let result = call(web, service, PARALLEL, "web_search", args, times)?;
            let words = words_of(&result);
            let found: Option<Value> = serde_json::from_str(&words).ok();
            let list = found.as_ref().and_then(|f| f["results"].as_array());
            Ok(list.map_or(words.clone(), |list| listed(list, results, "publish_date")))
        }
        Service::Searxng(at) => {
            let address = at.under(&format!("/search?q={}&format=json", in_query(query)));
            let answer = web.ask(&WebAsk {
                address: &address,
                post: None,
                headers: &[("Accept", "application/json")],
                own: true,
                redirects: 0,
                time: WEB_TIME,
                enough: &|_| false,
            })?;
            if answer.status == 403 {
                return Err(format!(
                    "{} refused the search (403). A SearXNG server gives results to a program only when its \
                     settings.yml lists json under search: formats:",
                    service.said()
                )
                .into());
            }
            if answer.status != 200 {
                return Err(refused(service, &answer));
            }
            let found: Value = serde_json::from_slice(&answer.body)
                .map_err(|_| format!("{} did not answer in JSON", service.said()))?;
            let list = found["results"]
                .as_array()
                .ok_or_else(|| format!("{} gave no list of results", service.said()))?;
            Ok(listed(list, results, "publishedDate"))
        }
    }
}

/// `text` as a value in an address's query.
fn in_query(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            out.push(char::from(b));
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// A service's list of results as text, the first `most` of them.
fn listed(list: &[Value], most: usize, date: &str) -> String {
    let one = |r: &Value| {
        let of = |key: &str| r[key].as_str().unwrap_or("").trim().to_string();
        let excerpts: Vec<&str> = r["excerpts"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .collect();
        let text = if excerpts.is_empty() {
            of("content")
        } else {
            excerpts.join("\n")
        };
        let mut out = format!("Title: {}\nURL: {}", of("title"), of("url"));
        if !of(date).is_empty() {
            out.push_str(&format!("\nPublished: {}", of(date)));
        }
        let (text, cut) = super::start_of(&text, MOST_OF_ONE);
        format!("{out}\n{text}{}", if cut { "..." } else { "" })
    };
    if list.is_empty() {
        return "No results.".into();
    }
    list.iter()
        .take(most)
        .map(one)
        .collect::<Vec<_>>()
        .join("\n\n---\n\n")
}

/// The words of a tool's result.
fn words_of(result: &Value) -> String {
    let parts: Vec<&str> = result["content"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|part| part["text"].as_str())
        .collect();
    if parts.is_empty() && !result["structuredContent"].is_null() {
        return result["structuredContent"].to_string();
    }
    if parts.is_empty() {
        return "No results.".into();
    }
    parts.join("\n")
}

/// One tool call on a service's MCP server.
fn call(
    web: &Web,
    service: &Service,
    server: &str,
    tool: &str,
    args: Value,
    times: &Times,
) -> Result<Value, Failed> {
    let address = WebAddress::parse(server)?;
    let post = |body: Value, session: Option<&str>, time: Duration| {
        let id = body["id"].clone();
        let started = Instant::now();
        let mut headers = vec![("Accept", "application/json, text/event-stream")];
        if id != 1 {
            headers.push(("MCP-Protocol-Version", PROTOCOL));
        }
        headers.extend(session.map(|s| ("Mcp-Session-Id", s)));
        web.ask(&WebAsk {
            address: &address,
            post: Some(body.to_string().as_bytes()),
            headers: &headers,
            own: false,
            redirects: 0,
            time,
            // A message with no id is answered by the status alone. A stream may stay open after the answer it was
            // opened for.
            enough: &|read| {
                id.is_null()
                    || (read.ends_with(b"\n\n") || read.ends_with(b"\r\n\r\n"))
                        && event(read, &id).is_some()
            },
        })
        .map(|answer| (answer, id))
        .map_err(|why| {
            let took = started.elapsed();
            Failed {
                details: format!(
                    "the request {} got no answer in {:.1} seconds: {why}",
                    body["method"],
                    took.as_secs_f32()
                ),
                why,
                stalled: took >= time,
            }
        })
    };
    let result_of = |(answer, id): (WebAnswer, Value)| -> Result<(Value, WebAnswer), Failed> {
        if answer.status != 200 {
            return Err(refused(service, &answer));
        }
        let said = serde_json::from_slice::<Value>(&answer.body)
            .ok()
            .or_else(|| event(&answer.body, &id))
            .ok_or_else(|| format!("{} gave an answer that cannot be read", service.said()))?;
        if !said["error"].is_null() {
            return Err(refused(service, &answer));
        }
        Ok((said["result"].clone(), answer))
    };
    let hello = json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
        "protocolVersion": PROTOCOL, "capabilities": {},
        "clientInfo": {"name": "workroom", "version": env!("CARGO_PKG_VERSION")}}});
    let (_, answer) = result_of(post(hello, None, times.hello)?)?;
    let session = answer.header("mcp-session-id").map(str::to_string);
    let ready = json!({"jsonrpc": "2.0", "method": "notifications/initialized"});
    post(ready, session.as_deref(), times.ready)?;
    let ask = json!({"jsonrpc": "2.0", "id": 2, "method": "tools/call",
        "params": {"name": tool, "arguments": args}});
    let (result, _) = result_of(post(ask, session.as_deref(), times.call)?)?;
    if result["isError"] == true {
        let words = words_of(&result);
        let (why, _) = super::start_of(&words, 600);
        return Err(format!("{} refused the search: {why}", service.said()).into());
    }
    Ok(result)
}

/// The JSON-RPC answer to request `id` among the events of a stream (`text/event-stream`).
fn event(body: &[u8], id: &Value) -> Option<Value> {
    let text = String::from_utf8_lossy(body).replace("\r\n", "\n");
    text.split("\n\n").find_map(|event| {
        let data: Vec<&str> = event
            .lines()
            .filter_map(|l| l.strip_prefix("data:"))
            .map(|d| d.strip_prefix(' ').unwrap_or(d))
            .collect();
        serde_json::from_str::<Value>(&data.join("\n"))
            .ok()
            .filter(|v| !id.is_null() && v["id"] == *id)
    })
}

/// Why a service did not search, in its own words where it gave some. Exa's words for free searches that are used up
/// are about making an account with it, so they are the details, and what the person can do is said in their place.
fn refused(service: &Service, answer: &WebAnswer) -> Failed {
    let said = serde_json::from_slice::<Value>(&answer.body)
        .ok()
        .or_else(|| event(&answer.body, &json!(1)))
        .or_else(|| event(&answer.body, &json!(2)));
    let words = said.and_then(|v| {
        [
            &v["error"]["message"],
            &v["error"],
            &v["message"],
            &v["detail"],
        ]
        .into_iter()
        .find_map(|w| w.as_str().map(str::to_string))
    });
    let wait = answer
        .header("retry-after")
        .and_then(|w| w.parse::<u64>().ok());
    if *service == Service::Exa && answer.status == 429 {
        let when = match wait {
            None | Some(0..=60) => "a minute".to_string(),
            Some(wait) => in_words(wait),
        };
        return Failed {
            why: format!(
                "the free searches of {} are used up for the moment. Try again in {when}, or choose another service \
                 in Settings, Network",
                service.said()
            ),
            details: words.map_or(String::new(), |words| {
                format!("It says: {}", super::start_of(&words, 600).0)
            }),
            stalled: false,
        };
    }
    let mut out = format!("{} refused the search", service.said());
    if answer.status == 429 {
        out.push_str(": it takes no more searches from here for now (429)");
    } else if answer.status != 200 {
        out.push_str(&format!(" ({})", answer.status));
    }
    if let Some(words) = words {
        out.push_str(&format!(". It says: {}", super::start_of(&words, 600).0));
    }
    if let Some(wait) = wait {
        out.push_str(&format!(" (try again in {})", in_words(wait)));
    }
    out.into()
}

fn in_words(seconds: u64) -> String {
    match seconds {
        0..=119 => format!("{seconds} seconds"),
        120..=7199 => format!("{} minutes", seconds.div_ceil(60)),
        _ => format!("{} hours", seconds.div_ceil(3600)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_result_is_found_in_a_stream_of_events() {
        let stream = b"event: message\r\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/message\"}\r\n\r\n\
            id: 7\r\ndata: {\"id\":2,\r\ndata: \"result\":{}}\r\n\r\n";
        assert!(event(stream, &json!(2)).unwrap()["result"].is_object());
        assert!(event(stream, &json!(3)).is_none());
        assert!(event(stream, &Value::Null).is_none());
    }

    #[test]
    fn a_refusal_is_said_with_the_services_own_words_and_when_to_try_again() {
        assert_eq!(
            refused(&Service::Parallel, &used_up(Some("5400"))).why,
            "Parallel (mcp.parallel.ai) refused the search: it takes no more searches from here for now (429). It says: \
             Free limit reached. (try again in 90 minutes)"
        );
    }

    fn used_up(wait: Option<&str>) -> WebAnswer {
        WebAnswer {
            address: WebAddress::parse(EXA).unwrap(),
            status: 429,
            headers: wait
                .map(|w| ("retry-after".into(), w.into()))
                .into_iter()
                .collect(),
            body: br#"{"jsonrpc":"2.0","error":{"code":-32000,"message":"Free limit reached."},"id":null}"#
                .to_vec(),
            cut: false,
            leads_to: None,
        }
    }

    #[test]
    fn exas_used_up_free_searches_are_said_in_plain_words_with_the_wait_it_names() {
        for (wait, when) in [
            (None, "a minute"),
            (Some("1"), "a minute"),
            (Some("50000"), "14 hours"),
        ] {
            let failed = refused(&Service::Exa, &used_up(wait));
            assert_eq!(
                failed.why,
                format!(
                    "the free searches of Exa (mcp.exa.ai) are used up for the moment. Try again in {when}, or \
                     choose another service in Settings, Network"
                )
            );
            assert_eq!(failed.details, "It says: Free limit reached.");
            assert!(!failed.stalled);
        }
    }

    #[test]
    fn two_tries_take_half_a_minute_at_most() {
        let one = TIMES.hello + TIMES.ready + TIMES.call;
        assert!(one * 2 <= Duration::from_secs(30));
    }

    #[test]
    fn results_are_listed_as_many_as_asked_for() {
        let list = [
            json!({"title": "A", "url": "https://a.example/", "publish_date": "2026-01-02", "excerpts": ["x", "y"]}),
            json!({"title": "B", "url": "https://b.example/", "content": "z"}),
            json!({"title": "C", "url": "https://c.example/"}),
        ];
        assert_eq!(
            listed(&list, 2, "publish_date"),
            "Title: A\nURL: https://a.example/\nPublished: 2026-01-02\nx\ny\n\n---\n\n\
             Title: B\nURL: https://b.example/\nz"
        );
        assert_eq!(listed(&[], 5, ""), "No results.");
        assert_eq!(in_query("a b&c=\u{e9}"), "a%20b%26c%3D%C3%A9");
    }

    #[test]
    fn a_persons_own_address_is_a_server_and_nothing_more() {
        let at = own_address("http://100.64.0.4:8888/searx/").unwrap();
        assert_eq!(
            at.under("/search?q=x").to_string(),
            "http://100.64.0.4:8888/searx/search?q=x"
        );
        assert_eq!(
            Service::Searxng(at).said(),
            "your own SearXNG server (100.64.0.4:8888)"
        );
        for bad in ["searx.local", "http://me:pw@searx.local/", "http://a/?q=1"] {
            assert!(own_address(bad).is_err(), "{bad}");
        }
    }
}
