//! Stand-in servers that put a prompt together as real ones do, and write no answer: a request for one fails the test.

use std::net::TcpListener;

use super::*;

/// What a stand-in was asked: the path, and the password it was brought.
type Asked = Arc<Mutex<Vec<(String, String)>>>;

/// In place of a status: the connection is held, and nothing is said on it.
const SILENT: u16 = 0;

/// A stand-in that answers each request with what `says` makes of its path and body. It counts what it was asked.
fn stand_in(says: impl Fn(&str, &Value) -> (u16, Value) + Send + 'static) -> (ModelServer, Asked) {
    let far = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = far.local_addr().unwrap().port();
    let asked = Asked::default();
    let kept = asked.clone();
    std::thread::spawn(move || {
        let mut held = Vec::new();
        for mut conn in far.incoming().flatten() {
            let mut text = Vec::new();
            let mut buf = [0u8; 4096];
            while !whole(&text) && !(text.starts_with(b"GET") && text.ends_with(b"\r\n\r\n")) {
                match conn.read(&mut buf) {
                    Ok(n) if n > 0 => text.extend_from_slice(&buf[..n]),
                    _ => break,
                }
            }
            let words = String::from_utf8_lossy(&text).to_string();
            let path = words.split(' ').nth(1).unwrap_or("").to_string();
            let bearer = words.split_once("Authorization: Bearer ");
            let bearer = bearer.and_then(|(_, r)| r.lines().next()).unwrap_or("");
            lock(&kept).push((path.clone(), bearer.to_string()));
            let (status, body) = says(&path, &json_in(&text).unwrap_or_default());
            if status == SILENT {
                held.push(conn);
                continue;
            }
            let body = body.to_string();
            let head = format!("HTTP/1.1 {status} X\r\nContent-Length: {}", body.len());
            let _ = conn.write_all(format!("{head}\r\n\r\n{body}").as_bytes());
        }
    });
    let server = ModelServer::parse(&format!("http://127.0.0.1:{port}"), "m").unwrap();
    (server, asked)
}

/// A chat template: what it makes of `enable_thinking` and `reasoning_effort`, or why it refuses them.
type Template = fn(Option<bool>, Option<&str>) -> Result<String, String>;

fn rendered(template: Template, body: &Value) -> Result<String, String> {
    assert_eq!(body["add_generation_prompt"], true);
    assert_eq!(body["model"], "m");
    let kwargs = &body["chat_template_kwargs"];
    template(
        kwargs["enable_thinking"].as_bool(),
        kwargs["reasoning_effort"].as_str(),
    )
}

/// A Qwen 4 as vLLM serves it.
fn qwen(enabled: Option<bool>, effort: Option<&str>) -> Result<String, String> {
    let effort = match (enabled, effort) {
        (Some(false), None) => "off",
        (_, None) => "low",
        (_, Some(e @ ("low" | "high" | "xhigh"))) => e,
        (_, Some(e)) => {
            return Err(format!(
                "unsupported Qwen4 reasoning_effort \"{e}\"; expected xhigh, high, low, or off"
            ))
        }
    };
    Ok(format!("Reasoning effort is set to {effort}."))
}

fn switch_only(enabled: Option<bool>, _: Option<&str>) -> Result<String, String> {
    Ok(if enabled == Some(false) {
        "<think></think>"
    } else {
        "<think>"
    }
    .into())
}

fn neither(_: Option<bool>, _: Option<&str>) -> Result<String, String> {
    Ok("hi".into())
}

/// Writes any word it is given.
fn echo(_: Option<bool>, effort: Option<&str>) -> Result<String, String> {
    Ok(format!("Reasoning: {}", effort.unwrap_or("medium")))
}

fn vllm(template: Template) -> (ModelServer, Asked) {
    stand_in(move |path, body| match path {
        "/v1/models" => (200, json!({"data": [{"id": "m", "max_model_len": 40960}]})),
        "/tokenize" => match rendered(template, body) {
            // As many tokens whatever the level: the count says nothing.
            Ok(prompt) => {
                let sum = prompt
                    .bytes()
                    .fold(7u32, |n, b| n.wrapping_mul(31) + u32::from(b));
                (
                    200,
                    json!({"count": 2, "max_model_len": 40960, "tokens": [1, sum]}),
                )
            }
            Err(why) => (400, json!({"error": {"message": why}})),
        },
        "/props?model=m&autoload=false" => (404, json!({})),
        _ => panic!("asked for {path}"),
    })
}

fn llama(template: Template, props: Value) -> (ModelServer, Asked) {
    stand_in(move |path, body| match path {
        "/props?model=m&autoload=false" => {
            let mut said = json!({"total_slots": 1, "is_sleeping": false});
            for (k, v) in props.as_object().unwrap() {
                said[k] = v.clone();
            }
            (200, said)
        }
        "/apply-template?autoload=false" => match rendered(template, body) {
            Ok(prompt) => (200, json!({"prompt": prompt})),
            Err(why) => (400, json!({"error": {"message": why}})),
        },
        _ => panic!("asked for {path}"),
    })
}

fn found(off: bool, efforts: &[&'static str], default: Option<&'static str>) -> Thinks {
    Thinks::Levels(Thinking {
        off,
        off_word: None,
        efforts: efforts.to_vec(),
        default,
    })
}

#[test]
fn vllm_is_asked_for_the_tokens_of_each_level() {
    let (server, asked) = vllm(qwen);
    assert_eq!(
        thinking_lately(&server),
        found(true, &["low", "high", "xhigh"], Some("low"))
    );
    // Kept: nothing is asked again.
    let before = lock(&asked).len();
    thinking_lately(&server);
    assert_eq!(lock(&asked).len(), before);
    // A newer answer of the server's lets it go.
    let same = Value::clone(&known_props(&server).unwrap());
    keep_newer(&server, Instant::now(), Ok(same));
    assert_eq!(known_thinking(&server), None);
    let (server, _) = vllm(switch_only);
    assert_eq!(thinking_lately(&server), found(true, &[], Some("medium")));
    let (server, _) = vllm(neither);
    assert_eq!(thinking_lately(&server), Thinks::Always);
}

#[test]
fn a_template_that_writes_any_word_offers_the_usual_ones_that_nothing_refuses() {
    let (server, _) = vllm(echo);
    let usual = found(false, &["low", "medium", "high"], Some("medium"));
    assert_eq!(thinking_lately(&server), usual);
    let (server, _) = vllm(|enabled, effort| match effort {
        Some("medium") => Err("no".into()),
        _ if enabled == Some(false) => Ok("off".into()),
        _ => echo(enabled, effort),
    });
    let some = found(true, &["low", "high"], None);
    assert_eq!(thinking_lately(&server), some);
}

/// Names for one prompt are one level, and a word the template reads past is none.
#[test]
fn a_level_that_changes_nothing_is_not_offered() {
    let (server, _) = vllm(|_, effort| match effort {
        Some("low" | "minimal") => Ok("little".into()),
        Some("high" | "xhigh" | "max") => Ok("much".into()),
        _ => Ok("as usual".into()),
    });
    assert_eq!(
        thinking_lately(&server),
        found(false, &["low", "max"], None)
    );
}

/// With the time in the prompt no two are the same, and none can be told from another.
#[test]
fn prompts_that_differ_by_themselves_say_nothing() {
    static N: AtomicUsize = AtomicUsize::new(0);
    let (server, _) = vllm(|_, _| Ok(format!("it is {}", N.fetch_add(1, Ordering::SeqCst))));
    assert_eq!(thinking_lately(&server), Thinks::Unknown);
}

#[test]
fn llamas_own_list_of_levels_is_taken_and_its_prompts_name_the_default() {
    let caps = |levels: Value| json!({"chat_template": "{{ enable_thinking }}", "chat_template_caps": {"reasoning_effort_levels": levels}});
    let (server, _) = llama(qwen, caps(json!(["low", "high", "xhigh"])));
    assert_eq!(
        thinking_lately(&server),
        found(true, &["low", "high", "xhigh"], Some("low"))
    );
    // It lists a word for off, which is sent then.
    let (server, _) = llama(
        |_, effort| Ok(effort.unwrap_or("high").into()),
        caps(json!(["none", "low", "high"])),
    );
    let Thinks::Levels(it) = thinking_lately(&server) else {
        panic!("levels");
    };
    assert_eq!(it.off_word.as_deref(), Some("none"));
    assert_eq!(
        (it.levels(), it.default),
        (vec!["off", "low", "high"], Some("high"))
    );
    // An empty list: on and off alone.
    let (server, asked) = llama(switch_only, caps(json!([])));
    assert_eq!(thinking_lately(&server), found(true, &[], Some("medium")));
    assert_eq!(lock(&asked).len(), 5, "no effort is tried");
    let none = json!({"chat_template": "{{ messages }}", "chat_template_caps": {"reasoning_effort_levels": []}});
    let (server, _) = llama(neither, none);
    assert_eq!(thinking_lately(&server), Thinks::Always);
}

/// An older llama.cpp lists nothing: its prompts say it, or else its template does.
#[test]
fn an_older_llama_is_known_by_its_prompts_or_its_template() {
    let (server, _) = llama(qwen, json!({"chat_template": "{{ enable_thinking }}"}));
    assert_eq!(
        thinking_lately(&server),
        found(true, &["low", "high", "xhigh"], Some("low"))
    );
    for (template, want) in [
        ("{{ enable_thinking }}", found(true, &[], None)),
        ("{{ messages }}", Thinks::Always),
        ("{{ reasoning_effort }}", Thinks::Unknown),
    ] {
        let (server, _) = stand_in(move |path, _| match path {
            "/props?model=m&autoload=false" => {
                (200, json!({"total_slots": 1, "chat_template": template}))
            }
            _ => (404, json!({})),
        });
        assert_eq!(thinking_lately(&server), want, "{template}");
    }
}

#[test]
fn a_sleeping_model_is_not_woken() {
    let props = json!({"is_sleeping": true, "chat_template": "{{ enable_thinking }}",
        "chat_template_caps": {"reasoning_effort_levels": ["low", "high"]}});
    let (server, asked) = llama(qwen, props);
    // Its levels are known, and which one it uses by itself is not.
    assert_eq!(
        thinking_lately(&server),
        found(true, &["low", "high"], None)
    );
    assert_eq!(lock(&asked).len(), 1);
}

/// How a server does now: what it says of itself (null: it has no such page), and which of its pages are silent.
struct Now {
    said: Value,
    busy: Vec<&'static str>,
}

/// A server with [`qwen`]'s template that a test makes busy or gives another model. It is llama.cpp's when it says a
/// chat template of itself, else vLLM's.
fn changing(said: Value) -> (ModelServer, Asked, Arc<Mutex<Now>>) {
    let busy = Vec::new();
    let now = Arc::new(Mutex::new(Now { said, busy }));
    let is = now.clone();
    let (server, asked) = stand_in(move |path, body| {
        let now = lock(&is);
        if now.busy.iter().any(|page| path.starts_with(page)) {
            return (SILENT, Value::Null);
        }
        let size = &now.said[MAX_MODEL_LEN];
        match path {
            "/props?model=m&autoload=false" if now.said.get("chat_template").is_some() => {
                (200, now.said.clone())
            }
            "/props?model=m&autoload=false" if now.said.get("error").is_some() => {
                (400, now.said.clone())
            }
            "/v1/models" if now.said.get("error").is_some() => {
                (200, json!({"data": [{"id": "m"}]}))
            }
            "/v1/models" if size.is_u64() => {
                (200, json!({"data": [{"id": "m", MAX_MODEL_LEN: size}]}))
            }
            "/apply-template?autoload=false" | "/tokenize" => match rendered(qwen, body) {
                Ok(prompt) => (200, json!({"prompt": prompt, "tokens": [prompt]})),
                Err(why) => (400, json!({"error": why})),
            },
            _ => (404, json!({})),
        }
    });
    (server, asked, now)
}

fn a_llama(levels: Value) -> Value {
    json!({"total_slots": 1, "chat_template": "{{ enable_thinking }}",
        "chat_template_caps": {"reasoning_effort_levels": levels}})
}

/// What llama.cpp's router answers of a model it has unloaded, with a 400.
fn unloaded() -> Value {
    json!({"error": {"code": 400, "message": "model is not loaded", "type": "invalid_request_error"}})
}

/// Makes what is kept of a server this much older.
fn later(server: &ModelServer, by: Duration) {
    let mut known = lock(&KNOWN);
    let kept = known.get_mut(&kept_as(server)).unwrap();
    kept.at -= by;
    if let Some(thought) = &mut kept.thinks {
        thought.at -= by;
    }
}

const PROMPTS: [&str; 2] = ["/apply-template", "/tokenize"];
const A_MINUTE: Duration = Duration::from_secs(61);

/// Busy with long conversations, it says what it is and gives no prompt in time: its levels stay, with its default.
#[test]
fn levels_stay_while_a_server_is_too_busy_for_its_prompts() {
    let levels = found(true, &["low", "high", "xhigh"], Some("low"));
    std::thread::scope(|scope| {
        for said in [
            a_llama(json!(["low", "high", "xhigh"])),
            json!({MAX_MODEL_LEN: 40960}),
        ] {
            let levels = &levels;
            scope.spawn(move || {
                let (server, asked, now) = changing(said);
                assert_eq!(thinking_lately(&server), *levels);
                later(&server, KEPT);
                lock(&now).busy = PROMPTS.to_vec();
                let count = || lock(&asked).len();
                assert_eq!(thinking_lately(&server), *levels, "busy");
                let before = count();
                assert_eq!(thinking_lately(&server), *levels);
                assert_eq!(count(), before, "not asked again at once");
                later(&server, A_MINUTE);
                assert_eq!(thinking_lately(&server), *levels, "still busy");
                assert!(count() > before, "asked again after a minute");
                // It has time again: a whole answer is kept as long as ever.
                lock(&now).busy.clear();
                later(&server, A_MINUTE);
                assert_eq!(thinking_lately(&server), *levels);
                let before = count();
                later(&server, A_MINUTE);
                assert_eq!(thinking_lately(&server), *levels);
                assert_eq!(count(), before);
            });
        }
    });
}

/// It serves another model, and is too busy to give that one's prompts: the levels of the one before are gone.
#[test]
fn levels_go_with_the_model_they_were_found_of() {
    std::thread::scope(|scope| {
        for (said, other, want) in [
            (
                a_llama(json!(["low", "high", "xhigh"])),
                a_llama(json!(["low", "medium"])),
                found(true, &["low", "medium"], None),
            ),
            (
                a_llama(json!([])),
                json!({"total_slots": 1, "chat_template": "{{ reasoning_effort }}"}),
                Thinks::Unknown,
            ),
            (
                json!({MAX_MODEL_LEN: 40960}),
                json!({MAX_MODEL_LEN: 8192}),
                Thinks::Unknown,
            ),
        ] {
            scope.spawn(move || {
                let (server, _, now) = changing(said);
                assert!(matches!(thinking_lately(&server), Thinks::Levels(_)));
                later(&server, KEPT);
                *lock(&now) = Now {
                    said: other,
                    busy: PROMPTS.to_vec(),
                };
                assert_eq!(thinking_lately(&server), want);
            });
        }
    });
}

/// Not even what it says of itself comes in time. That is no other model; an answer that it has no such page may be.
#[test]
fn levels_stay_while_a_server_is_silent_unless_a_person_asked_anew() {
    let (server, _, now) = changing(a_llama(json!(["low", "high", "xhigh"])));
    let levels = thinking_lately(&server);
    assert_eq!(levels, found(true, &["low", "high", "xhigh"], Some("low")));
    later(&server, KEPT);
    lock(&now).busy = vec!["/"];
    assert_eq!(thinking_lately(&server), levels, "silent");
    assert!(known_props(&server).is_none());
    drop_kept(&server, Instant::now());
    assert_eq!(thinking_lately(&server), Thinks::Unknown, "asked anew");
    // It answers again, and then has no such page.
    lock(&now).busy.clear();
    later(&server, A_MINUTE);
    assert_eq!(thinking_lately(&server), levels);
    later(&server, KEPT);
    lock(&now).said = Value::Null;
    assert_eq!(thinking_lately(&server), Thinks::Unknown);
}

/// It was asked for its room while it was awake. Since then its model fell asleep or was unloaded, or it is silent: a
/// request for a prompt would load the model, so none is sent, and what it said of itself is not lost.
#[test]
fn a_model_that_fell_asleep_since_it_was_asked_is_not_woken() {
    let awake = a_llama(json!(["low", "high"]));
    let mut asleep = awake.clone();
    asleep["is_sleeping"] = json!(true);
    std::thread::scope(|scope| {
        for (said, busy) in [
            (asleep, vec![]),
            (unloaded(), vec![]),
            (awake.clone(), vec!["/props"]),
        ] {
            let awake = awake.clone();
            scope.spawn(move || {
                let (server, asked, now) = changing(awake);
                assert!(props_lately(&server).is_some());
                later(&server, Duration::from_secs(500));
                *lock(&now) = Now { said, busy };
                let levels = found(true, &["low", "high"], None);
                assert_eq!(thinking_lately(&server), levels);
                let paths: Vec<_> = lock(&asked).iter().map(|(path, _)| path.clone()).collect();
                assert!(
                    paths.iter().filter(|p| p.starts_with("/props")).count() == 2,
                    "asked how it is now: {paths:?}"
                );
                assert!(paths.iter().all(|p| !p.starts_with("/apply-template")));
                assert!(known_props(&server).as_deref().and_then(share_of).is_some());
            });
        }
    });
}

/// A router that has unloaded the model says so at once: the turn that loads it again keeps its level.
#[test]
fn levels_stay_while_a_router_has_the_model_unloaded() {
    let (server, asked, now) = changing(a_llama(json!(["low", "high", "xhigh"])));
    let levels = found(true, &["low", "high", "xhigh"], Some("low"));
    assert_eq!(thinking_lately(&server), levels);
    later(&server, KEPT);
    lock(&now).said = unloaded();
    let prompts = || {
        let asked = lock(&asked);
        let prompts = asked.iter().filter(|(p, _)| p.starts_with(PROMPTS[0]));
        prompts.count()
    };
    let before = prompts();
    assert_eq!(thinking_lately(&server), levels);
    assert_eq!(prompts(), before);
    drop_kept(&server, Instant::now());
    assert_eq!(thinking_lately(&server), Thinks::Unknown, "asked anew");
}

/// vLLM never has `/props`: that page's 404 does not let its levels go while its list of models is late.
#[test]
fn levels_stay_while_a_list_of_models_is_late() {
    let (server, _, now) = changing(json!({MAX_MODEL_LEN: 40960}));
    let levels = thinking_lately(&server);
    assert!(matches!(levels, Thinks::Levels(_)));
    later(&server, KEPT);
    lock(&now).busy = vec!["/v1/models"];
    assert_eq!(thinking_lately(&server), levels);
}

#[test]
fn a_server_that_has_no_such_page_or_says_nothing_is_not_known() {
    let (server, _) = stand_in(|path, _| match path {
        "/v1/models" => (200, json!({"data": [{"id": "m", "max_model_len": 40960}]})),
        _ => (404, json!({})),
    });
    assert_eq!(thinking_lately(&server), Thinks::Unknown);
    // One that gives no size may be in front of others, and load one to answer: it is asked for no prompt.
    let (server, asked) = stand_in(|path, _| match path {
        "/v1/models" => (200, json!({"data": [{"id": "m"}]})),
        _ => (404, json!({})),
    });
    assert_eq!(thinking_lately(&server), Thinks::Unknown);
    assert!(lock(&asked).iter().all(|(path, _)| path != "/tokenize"));
    let begun = Instant::now();
    assert_eq!(
        thinking_lately(&super::super::tests::serve(None)),
        Thinks::Unknown
    );
    assert!(begun.elapsed() < SERVER_TIME * 2);
}

/// The password kept for the account goes with every question. A server that is spoken to over https and speaks none says
/// nothing.
#[test]
fn a_server_with_a_password_is_asked_with_it() {
    const WORD: &str = "a-made-up-word";
    let place = testdir::TestDir::new("model-server", "thinking");
    let home = place.path().to_path_buf();
    let (plain, asked) = vllm(qwen);
    let ours = super::super::tests::wants_password(&plain, &home, "ours");
    assert_eq!(thinking_lately(&ours), Thinks::Unknown);
    assert!(
        lock(&asked).is_empty(),
        "with no password kept it is not asked"
    );
    forget(&ours);
    let bound = keys::Bound::of(&ours).unwrap();
    keys::set(&home, keys::Owner::Login("ours"), WORD, &bound, 1).unwrap();
    assert!(matches!(thinking_lately(&ours), Thinks::Levels(_)));
    let brought = lock(&asked).clone();
    assert!(brought.len() > 5 && brought.iter().all(|(_, word)| word == WORD));
    let mut over_tls = super::super::tests::serve(Some("HTTP/1.1 400 Bad Request\r\n\r\n"));
    over_tls.scheme = Scheme::Https;
    assert_eq!(thinking_lately(&over_tls), Thinks::Unknown);
}
