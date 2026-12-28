//! A key in what a person sends to an agent is noticed before anything is sent. Every request passes here on its way to
//! its route: one that carries a person's words to an agent ([`words_of`]) and holds a key by its known beginning
//! (`agent::keys`) is refused with 409, the words of the notice, and `api.key`: what was found, for the page's "Take it
//! out". The same request with `"key_anyway": true` goes on, and the record then says that it was chosen, never the key.
//!
//! The check is here alone: the page and `workroom task` show what it says. It makes no network call, and keeps and logs
//! nothing of the text; what it found goes back only to who sent it.

use std::collections::BTreeSet;

use agent::keys::{self, Key};

use super::*;

const NOTICE: &str = "This looks like a key. If you send it, the agent and the model it works with read it, and it stays in this conversation.";

/// The fields of a request that hold a person's words. `answers` has one for each question. The title is looked at last:
/// it is often the start of the prompt, cut short, also in the middle of a key.
const TEXTS: [&str; 6] = ["prompt", "text", "message", "why", "answers", "title"];

/// Look at a request, then hand it to its route. `gone` is that one's ([`carry_out`]).
pub(super) fn route(engine: &Arc<Engine>, req: &Request, gone: &dyn Fn() -> bool) -> R<Value> {
    let parts: Vec<&str> = req.path.trim_matches('/').split('/').collect();
    let what = words_of(&parts).filter(|_| req.method == "POST");
    // A body that is no JSON is the route's to refuse.
    let Some((what, body)) = what.zip(serde_json::from_slice::<Value>(&req.body).ok()) else {
        return carry_out(engine, req, gone);
    };
    let found = found_in(&body);
    if found.is_empty() || tried_again(engine, &parts, &body) {
        return carry_out(engine, req, gone);
    }
    if body["key_anyway"] != json!(true) {
        return Err(notice(&found));
    }
    // Asked before the answer goes in: an answered request may be gone after it.
    let subject = subject_of(engine, &parts);
    let done = carry_out(engine, req, gone)?;
    let subject = subject.unwrap_or_else(|| format!("task/{}", done["id"]));
    let mut begins: Vec<&str> = found.iter().map(|f| f.head).collect();
    begins.sort_unstable();
    begins.dedup();
    let mut detail = json!({"what": what, "begins": begins.join(", ")});
    if let Some(org) = org_of(engine, &parts) {
        detail["org"] = json!(org);
    }
    engine.happened("person", "prompt.key_anyway", &subject, detail);
    Ok(done)
}

/// What a request sends to an agent in a person's words, if it does.
fn words_of(parts: &[&str]) -> Option<&'static str> {
    Some(match parts {
        // An agent's idea may be started with a person's own words.
        ["api", "tasks"] | ["api", "proposals", _, "accept"] => "a new task",
        ["api", "chats"] => "a new chat",
        ["api", "tasks", _, "prompt"] => "a message",
        ["api", "tasks", _, "queued", _, "edit"] => "a waiting message",
        ["api", "tasks", _, "move" | "outcome"] => "a note for the next agent",
        ["api", "tasks", _, "requests"] => "a request to a goal",
        ["api", "permissions", _, "answer"] => "an answer",
        ["api", "rooms", _, "say"] => "a message to a team chat",
        ["api", "projects", _, "own-words"] => "the sentences of a quick check",
        ["api", "projects", _, "tries"] => "a new task",
        ["api", "tasks", _, "sides"] | ["api", "tasks", _, "sides", _, "ask"] => "a side question",
        ["api", "tasks", _, "hand-over"] => "the reason a task is handed over",
        // An agent's notes are told in every new task of it, and its skills opened there: also one it suggested and the
        // person approves.
        ["api", "orgs", _, "agents", _, "notes" | "skills"]
        | ["api", "orgs", _, "agents", _, "notes" | "skills", _]
        | ["api", "suggestions", _, "approve" | "trial"] => "an agent's note or skill",
        _ => return None,
    })
}

/// What the record's entry is about; none yet for what is only being made.
fn subject_of(engine: &Engine, parts: &[&str]) -> Option<String> {
    match parts {
        ["api", "tasks", id, _, ..] => Some(format!("task/{id}")),
        ["api", "rooms", id, _] => Some(format!("room/{id}")),
        ["api", "projects", id, _] => Some(format!("project/{id}")),
        ["api", "permissions", id, _] => {
            Some(format!("task/{}", engine.task_that_asked(id.parse().ok()?)))
        }
        // As the entries of the notes themselves.
        ["api", "orgs" | "suggestions", ..] => Some("agents".into()),
        _ => None,
    }
}

/// The organization of an agent's note or skill: its entry names no task or project that would say it.
fn org_of(engine: &Engine, parts: &[&str]) -> Option<String> {
    match parts {
        ["api", "orgs", org, ..] => Some(org.to_string()),
        ["api", "suggestions", id, _] => engine.org_of_suggestion(id.parse().ok()?),
        _ => None,
    }
}

/// The last message of a task or a side question sent once more, as "Try again" and "Ask again" do: the agent and the
/// conversation have it already.
fn tried_again(engine: &Engine, parts: &[&str], body: &Value) -> bool {
    let (["api", "tasks", id, "prompt"] | ["api", "tasks", _, "sides", id, "ask"], Some(text)) =
        (parts, body["text"].as_str())
    else {
        return false;
    };
    let attached = body["attachments"]
        .as_array()
        .is_some_and(|a| !a.is_empty());
    !attached
        && id
            .parse()
            .is_ok_and(|id| engine.last_prompt(id).is_some_and(|p| p == text.trim()))
}

/// A key found, and the attached file it stands in.
#[derive(Debug, PartialEq)]
struct Found {
    key: String,
    head: &'static str,
    sign_in: bool,
    file: Option<String>,
}

fn found_in(body: &Value) -> Vec<Found> {
    let mut out: Vec<Found> = Vec::new();
    // What is in `out`, by file and key, in order: a request may hold a hundred thousand.
    let mut had: BTreeSet<(Option<String>, String)> = BTreeSet::new();
    let mut look = |text: &str, file: Option<&str>| {
        for k in keys::find(text) {
            let Key { start, end, head } = k;
            let one = (file.map(str::to_string), text[start..end].to_string());
            // Cut short at the text's end, it is the start of one that was found: the next in order, if there is one.
            let cut = file.is_none()
                && end == text.len()
                && (had.range(&one..).next())
                    .is_some_and(|(f, k)| f.is_none() && k.starts_with(&one.1));
            if !cut && had.insert(one.clone()) {
                out.push(Found {
                    key: one.1,
                    head,
                    sign_in: k.is_sign_in(),
                    file: one.0,
                });
            }
        }
    };
    for field in TEXTS {
        match &body[field] {
            // As `workroom task` marks a title it cut.
            Value::String(s) => look(s.trim_end_matches('…'), None),
            Value::Object(o) => o
                .values()
                .filter_map(Value::as_str)
                .for_each(|s| look(s, None)),
            _ => {}
        }
    }
    for a in body["attachments"].as_array().into_iter().flatten() {
        // A past task's summary is written by the server, whatever is sent with it.
        if a["task"].is_i64() {
            continue;
        }
        // A place the message replies to: what was marked there, and what the person says about it.
        if a["mark"].is_object() {
            for (part, name) in [("words", "the words you marked"), ("remark", "your remark")] {
                look(a["mark"][part].as_str().unwrap_or(""), Some(name));
            }
            continue;
        }
        let name = a["name"].as_str().unwrap_or("a file");
        if let Some(text) = a["text"].as_str() {
            look(text, Some(name));
        } else if let Some(text) = text_of_bytes(a) {
            look(&text, Some(name));
        }
    }
    // The longest first: one that is a part of another must not be taken out of it.
    out.sort_by_key(|f| std::cmp::Reverse(f.key.len()));
    out
}

/// The words of a file sent as its bytes, when it is a text (one too long to go as words). No picture is.
fn text_of_bytes(a: &Value) -> Option<String> {
    use base64ct::{Base64, Encoding};
    let image = a["type"]
        .as_str()
        .is_some_and(|t| t.trim().to_ascii_lowercase().starts_with("image/"));
    let bytes = Base64::decode_vec(a["data"].as_str().filter(|_| !image)?).ok()?;
    String::from_utf8(bytes).ok()
}

fn notice(found: &[Found]) -> Refusal {
    let keys: Vec<Value> = found
        .iter()
        .map(|f| json!({"key": f.key, "file": f.file}))
        .collect();
    Refusal {
        status: 409,
        text: NOTICE.into(),
        api: Some(json!({"key": {"found": keys, "accounts": found.iter().any(|f| f.sign_in)}})),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Put together here so that no scan of this repository stops on one.
    fn fake(head: &str) -> String {
        format!("{head}{}", "q7Zk2Xw9Lm4Rt8Vb3Np6".repeat(2))
    }

    #[test]
    fn a_key_is_found_in_each_field_a_person_writes_in_and_in_files() {
        use base64ct::{Base64, Encoding};
        let key = fake("npm_");
        let said = format!("Use {key}, please");
        let bytes = Base64::encode_string(said.as_bytes());
        for (body, file) in [
            (json!({"title": "Hi", "prompt": said}), None),
            (json!({"title": said}), None),
            (json!({"text": said}), None),
            (json!({"decision": "deny", "message": said}), None),
            (json!({ "why": said }), None),
            (json!({"answers": {"Which key?": said, "Why?": "no"}}), None),
            (
                json!({"text": "", "attachments": [{"name": "a.env", "text": said}]}),
                Some("a.env"),
            ),
            (
                json!({"attachments": [{"name": "long.log", "type": "text/plain", "data": bytes}]}),
                Some("long.log"),
            ),
            (
                json!({"text": "", "attachments": [{"mark": {"words": said, "remark": "why?"}}]}),
                Some("the words you marked"),
            ),
            (
                json!({"text": "", "attachments": [{"mark": {"words": "Two", "remark": said}}]}),
                Some("your remark"),
            ),
        ] {
            let found = found_in(&body);
            assert_eq!(found.len(), 1, "{body}");
            assert_eq!((found[0].key.as_str(), found[0].head), (&*key, "npm_"));
            assert_eq!(found[0].file.as_deref(), file);
        }
        // What is no person's text: a picture, a past task's summary, a setting beside the words.
        for body in [
            json!({"attachments": [{"name": "a.png", "type": "image/png", "data": bytes}]}),
            json!({"attachments": [{"name": "t.md", "task": 4, "text": said}]}),
            json!({"model": said, "prompt": "Update to 0123456789abcdef0123456789abcdef01234567"}),
        ] {
            assert_eq!(found_in(&body), [], "{body}");
        }
    }

    fn named(path: &str) -> Option<&'static str> {
        words_of(&path.trim_matches('/').split('/').collect::<Vec<_>>())
    }

    #[test]
    fn a_side_question_is_looked_at_when_it_is_asked_and_not_when_it_is_stopped() {
        for path in ["/api/tasks/7/sides", "/api/tasks/7/sides/12/ask"] {
            assert_eq!(named(path), Some("a side question"), "{path}");
        }
        for path in [
            "/api/tasks/7/sides/12/stop",
            "/api/tasks/7/sides/12/discard",
        ] {
            assert_eq!(named(path), None, "{path}");
        }
    }

    #[test]
    fn one_task_for_several_agents_is_looked_at_as_a_new_task() {
        assert_eq!(named("/api/projects/3/tries"), Some("a new task"));
        for path in [
            "/api/projects/3/tries/1/start",
            "/api/projects/3/tries/1/keep",
        ] {
            assert_eq!(named(path), None, "{path}");
        }
    }

    #[test]
    fn an_agents_note_or_skill_is_looked_at_when_it_is_written_or_approved_and_not_when_it_goes() {
        let notes = "/api/orgs/default/agents/ada/notes";
        let skills = "/api/orgs/default/agents/ada/skills";
        for path in [
            notes,
            &format!("{notes}/make-data-first"),
            skills,
            &format!("{skills}/clean-stock-list"),
            "/api/suggestions/4/approve",
            "/api/suggestions/4/trial",
        ] {
            assert_eq!(named(path), Some("an agent's note or skill"), "{path}");
        }
        for path in [
            &format!("{notes}/make-data-first/remove"),
            &format!("{skills}/clean-stock-list/remove"),
            "/api/orgs/default/agents/ada/note-changes/2/undo",
            "/api/suggestions/4/dismiss",
        ] {
            assert_eq!(named(path), None, "{path}");
        }
    }

    #[test]
    fn why_a_task_is_handed_over_is_looked_at() {
        assert_eq!(
            named("/api/tasks/7/hand-over"),
            Some("the reason a task is handed over")
        );
    }

    #[test]
    fn the_notice_names_accounts_only_for_a_sign_in_and_keeps_the_key_out_of_its_words() {
        let said = |head: &str| {
            let r = notice(&found_in(&json!({"text": fake(head)})));
            assert_eq!((r.status, r.text.as_str()), (409, NOTICE));
            r.api.unwrap()["key"].take()
        };
        assert_eq!(said("sk-ant-oat01-")["accounts"], true);
        let other = said("glpat-");
        assert_eq!(other["accounts"], false);
        assert_eq!(other["found"][0]["key"], json!(fake("glpat-")));
    }

    #[test]
    fn a_key_that_is_a_part_of_another_comes_after_it() {
        let (short, long) = (fake("npm_"), format!("{}Zz9", fake("npm_")));
        let found = found_in(&json!({"text": format!("{short} {long}")}));
        let keys: Vec<&str> = found.iter().map(|f| f.key.as_str()).collect();
        assert_eq!(keys, [long.clone(), short]);
        // A title that is the start of the prompt, cut in the middle of the key, is no second one.
        let prompt = format!("My key is {long} for the upload");
        for cut in [30, 40, prompt.len()] {
            for mark in ["", "…"] {
                let title = format!("{}{mark}", &prompt[..cut]);
                let found = found_in(&json!({"title": title, "prompt": prompt}));
                assert_eq!(found.len(), 1, "{title}: {found:?}");
                assert_eq!(found[0].key, long);
            }
        }
    }

    /// Some MB of keys, each another one, in one text and each at the end of its own. Compared with all before it, each
    /// takes minutes; the limit is wide, for a machine with other work.
    #[test]
    fn a_hundred_thousand_keys_are_told_apart_at_once() {
        const MANY: usize = 100_000;
        let key = |i: usize| format!("{}{i:08}q7Zk2Xw9Lm4R", "npm_");
        let text: Vec<String> = (0..MANY).map(key).collect();
        let answers: serde_json::Map<String, Value> =
            (0..MANY).map(|i| (i.to_string(), json!(key(i)))).collect();
        let bodies = [
            json!({"text": text.join(" ")}),
            json!({ "answers": answers }),
        ];
        let until = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let looks = bodies.map(|body| {
            let (done, over) = std::sync::mpsc::channel();
            std::thread::spawn(move || {
                let _ = done.send(found_in(&body).len());
            });
            over
        });
        let found = looks.map(|over| {
            over.recv_timeout(until.saturating_duration_since(std::time::Instant::now()))
        });
        assert_eq!(found, [Ok(MANY), Ok(MANY)], "told apart within a minute");
    }
}
