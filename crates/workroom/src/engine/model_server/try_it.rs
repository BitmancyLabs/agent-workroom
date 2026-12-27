//! "Try it", in the form that adds a model server of the person's own: one short question with one tool in it, before
//! anything is saved. An agent does its work through tools, so a model that cannot call one can do no task, and the
//! person learns it here and not from a task that fails.
//!
//! - The question goes out from this machine, outside any sandbox, only when the person presses, with the password they
//!   typed or a placeholder: over the API that the chosen agent program speaks, Anthropic's Messages API for Claude Code and the
//!   OpenAI chat API for the others.
//! - The tool does nothing: whether the model asks for it is all that is looked at, and nothing is carried out.
//! - What the server says is told in plain words ([`judge`]), with a short piece of its own where it refused.
//! - A server loads some models only when they are asked something, and says their context size only then (Ollama, LM
//!   Studio): it is asked about itself once more afterwards ([`find::look`]), and what it says takes the kept
//!   answer's place.
//! - It ends when nobody waits for it any more (the browser ended its connection: the dialog was closed, or another
//!   question took its place), and at most [`MAX_TRIES`] go on at once.

use super::*;

/// The most questions under way at once, whoever asks: each holds a connection of the page, and works a model.
const MAX_TRIES: usize = 3;
static TRIES: AtomicUsize = AtomicUsize::new(0);

/// A place among the questions under way, given back when it is dropped.
struct Place(&'static AtomicUsize);

impl Place {
    fn take(of: &'static AtomicUsize) -> Option<Place> {
        of.fetch_update(Ordering::SeqCst, Ordering::SeqCst, |n| {
            (n < MAX_TRIES).then_some(n + 1)
        })
        .ok()
        .map(|_| Place(of))
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

/// How long the answer may take: a server may have to read many gigabytes from the disk first.
const TRY_TIME: Duration = Duration::from_secs(120);
/// The room for the answer. A model that thinks before it calls the tool needs some of it for that.
const ANSWER_TOKENS: u32 = 1024;
/// The most of a server's own words that is told.
const MAX_QUOTE: usize = 240;
const TOOL: &str = "get_time";

/// The API a program asks its model over.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Api {
    /// `POST /v1/messages`.
    Messages,
    /// `POST /v1/chat/completions`.
    Chat,
}

/// What came of the question: the word the page goes by, whether agents can work with the model (None: not known), and
/// the words for the person.
#[derive(Debug, PartialEq)]
struct Verdict {
    result: &'static str,
    works: Option<bool>,
    said: String,
}

fn verdict(result: &'static str, works: Option<bool>, said: impl Into<String>) -> Verdict {
    Verdict {
        result,
        works,
        said: said.into(),
    }
}

impl Engine {
    /// `POST /api/model-servers/try` with `{"kind", "base_url", "model"}`, the form's values as they are: nothing is
    /// saved, and no account is needed. `password` is one typed there, `account` an account whose kept password is asked
    /// with. `gone`: whether the one who asked still waits.
    pub fn try_model_server(&self, body: &Value, gone: &dyn Fn() -> bool) -> R<Value> {
        let text = |key: &str| body[key].as_str().unwrap_or("").trim().to_string();
        let kind = AgentKind::ALL
            .into_iter()
            .find(|k| k.word() == text("kind"))
            .filter(|k| k.takes("server"))
            .ok_or_else(|| bad_input("say which agent program is to run on the server (kind)"))?;
        let key = !text("password").is_empty() || !text("account").is_empty();
        let address = agent::server::address_typed(&text("base_url")).map_err(bad_input)?;
        let server = ModelServer::parse(&self.found_out(&address, "", key)?, &text("model"))
            .map_err(bad_input)?;
        self.may_be_asked(&server)?;
        let password = self.password_for(&server, body)?;
        let api = match kind {
            AgentKind::Claude => Api::Messages,
            _ => Api::Chat,
        };
        let Some(_place) = Place::take(&TRIES) else {
            return Err(no(
                429,
                format!(
                    "{MAX_TRIES} questions to model servers are under way already. Wait until one has its answer, then try \
                     again"
                ),
            ));
        };
        Ok(try_it(&server, password.as_ref(), api, TRY_TIME, gone))
    }

    /// Whether Workroom can ask the server at an address from a form itself.
    pub(super) fn may_be_asked(&self, server: &ModelServer) -> R<()> {
        if self.is_this_page(&server.host, server.port) {
            return Err(bad_input(format!(
                "{} is Workroom's own page, not a model server",
                server.base_url()
            )));
        }
        Ok(())
    }

    /// The password a form asks a server with: the one typed there (`password`), or the one kept for `account`, which goes
    /// only to the server it was set for.
    pub(super) fn password_for(&self, server: &ModelServer, body: &Value) -> R<Option<Password>> {
        let word = |key: &str| body[key].as_str().unwrap_or("").trim();
        if let Some(typed) =
            Password::typed(word("password"), server, unencrypted(body)).map_err(bad_input)?
        {
            return Ok(Some(typed));
        }
        let account = word("account");
        if account.is_empty() {
            return Ok(None);
        }
        let at = agent::server::PasswordAt {
            data: self.home.clone(),
            account: account.to_string(),
            unencrypted: unencrypted(body),
        };
        let asked = server.clone().with_password(at).map_err(bad_input)?;
        Password::kept(&asked).map_err(bad_input)
    }
}

/// Whether the person lets the key of a form go unencrypted to its server (`"key_unencrypted": true`), as an account's own
/// `wants_password = "unencrypted"` does.
pub(super) fn unencrypted(body: &Value) -> bool {
    body["key_unencrypted"] == true
}

/// Ask the question, and then the server about itself.
fn try_it(
    server: &ModelServer,
    password: Option<&Password>,
    api: Api,
    time: Duration,
    gone: &dyn Fn() -> bool,
) -> Value {
    let found = ask(server, password, api, time, gone);
    let context = (found.result != LET_GO)
        .then(|| find::look(server, password))
        .flatten()
        .and_then(|now| now.models.into_iter().find(|m| m.name == server.model))
        .and_then(|m| m.context);
    json!({"result": found.result, "works": found.works, "said": found.said, "context": context})
}

/// The word for a question that nobody waited for; nobody reads it either.
const LET_GO: &str = "let_go";

fn ask(
    server: &ModelServer,
    password: Option<&Password>,
    api: Api,
    time: Duration,
    gone: &dyn Fn() -> bool,
) -> Verdict {
    let place = server.place();
    // The connection is there at once or not at all; the time is for the model.
    let conn = match connect(server, password, Instant::now() + SERVER_TIME) {
        Ok(conn) => conn,
        Err(why) => return verdict("no_server", Some(false), why.said(server)),
    };
    let until = Instant::now() + time;
    let (path, question) = question(api, &server.model);
    let slow = |what: &str| {
        verdict(
            "slow",
            None,
            format!(
                "{what} in {} seconds, so it is not known whether the model can do tasks. The server may still be \
                 loading it, or have much to do: try again in a while.",
                time.as_secs()
            ),
        )
    };
    let everything = |_| true;
    match ask_on(
        conn,
        password,
        &place,
        path,
        Some(&question),
        until,
        Some(gone),
        everything,
    ) {
        // A password is asked for by the status alone; any other answer is judged by what it says, so all of it has to
        // be there.
        Ok(a) if a.cut && !matches!(a.status, 401 | 403) => {
            slow("The server began to answer and did not finish")
        }
        Ok(a) if password.is_some() && matches!(a.status, 401 | 403) => verdict(
            "password_refused",
            Some(false),
            "The server didn't accept the key. Check it, and try again.",
        ),
        Ok(a) => judge(
            api,
            &server.model,
            a.status,
            json_in(&a.text).as_ref(),
            password,
        ),
        Err(NoAnswer::Slow) => slow("No answer"),
        Err(NoAnswer::LetGo) => verdict(LET_GO, None, "Nobody waited for the answer any more."),
        Err(NoAnswer::Closed | NoAnswer::NoHttp) => verdict(
            "no_answer",
            Some(false),
            format!("{place} took the question but didn't answer the way a model server does."),
        ),
    }
}

/// The question, and where it goes. The model is not forced to use the tool: many servers cannot do that, and a task
/// needs a model that turns to its tools by itself.
fn question(api: Api, model: &str) -> (&'static str, Value) {
    let about = "Tells the time in a city.";
    let takes =
        json!({"type": "object", "properties": {"city": {"type": "string"}}, "required": ["city"]});
    let messages = json!([{"role": "user", "content": "What time is it in Paris now? Use the get_time tool to find out."}]);
    match api {
        Api::Messages => (
            "/v1/messages",
            json!({"model": model, "max_tokens": ANSWER_TOKENS, "messages": messages,
                "tools": [{"name": TOOL, "description": about, "input_schema": takes}]}),
        ),
        Api::Chat => (
            "/v1/chat/completions",
            json!({"model": model, "max_tokens": ANSWER_TOKENS, "messages": messages, "stream": false,
                "tools": [{"type": "function", "function": {"name": TOOL, "description": about, "parameters": takes}}]}),
        ),
    }
}

/// What a server's answer to the question means for the person. It is quoted without the password it was
/// asked with (`unsaid`).
fn judge(
    api: Api,
    model: &str,
    status: u16,
    body: Option<&Value>,
    unsaid: Option<&Password>,
) -> Verdict {
    let own = body.map(|b| own_words(b, unsaid)).unwrap_or_default();
    let quote = if own.is_empty() {
        String::new()
    } else {
        format!(" It said: “{own}”")
    };
    let low = own.to_lowercase();
    let refused = !(200..300).contains(&status);
    if matches!(status, 401 | 403) {
        return verdict(
            "password",
            Some(false),
            "The server asks for an API key. Give it above, and try again.",
        );
    }
    if body.is_some_and(find::says_loading) {
        return verdict(
            "loading",
            None,
            "The server is still loading its model. Try again in a while.",
        );
    }
    // Some servers answer an address they do not know with 200 and an error (LM Studio).
    if low.contains("unexpected endpoint") {
        return no_such_api(api);
    }
    if matches!(status, 404 | 405) {
        return if low.contains("model") {
            verdict(
                "no_model",
                Some(false),
                format!("The server doesn't know the model {model}: check its name.{quote}"),
            )
        } else {
            no_such_api(api)
        };
    }
    if !refused {
        if let Some(found) = body.and_then(|b| answered(api, b)) {
            return found;
        }
    }
    if ["tool", "jinja", "function"]
        .iter()
        .any(|w| low.contains(w))
    {
        return verdict(
            "tools_refused",
            Some(false),
            format!(
                "The server takes no tools for this model, so an agent can't do tasks with it. Choose another model, or \
                 start the server with its options for tools.{quote}"
            ),
        );
    }
    if refused {
        return verdict(
            "refused",
            Some(false),
            format!("The server refused the question (error {status}).{quote}"),
        );
    }
    verdict(
        "no_answer",
        Some(false),
        format!("The server answered, but not the way a model server does.{quote}"),
    )
}

fn no_such_api(api: Api) -> Verdict {
    verdict(
        "no_api",
        Some(false),
        match api {
            Api::Messages => {
                "Claude Code can't use this server: it doesn't speak Anthropic's Messages API (/v1/messages). Choose \
                 another program above, such as Model only."
            }
            Api::Chat => {
                "This program can't use the server: it doesn't speak the OpenAI chat API (/v1/chat/completions)."
            }
        },
    )
}

/// What the model did, when the answer is one of its API: it asked for the tool, it was cut off, or it only wrote.
fn answered(api: Api, body: &Value) -> Option<Verdict> {
    let named = |name: &Value| name.as_str() == Some(TOOL);
    let (asked, cut) = match api {
        Api::Messages => {
            let parts = body["content"].as_array()?;
            (
                parts
                    .iter()
                    .any(|p| p["type"] == "tool_use" && named(&p["name"])),
                body["stop_reason"] == "max_tokens",
            )
        }
        Api::Chat => {
            let first = body["choices"].as_array()?.first()?;
            let message = first["message"].as_object()?;
            let calls = message.get("tool_calls").and_then(Value::as_array);
            (
                calls
                    .into_iter()
                    .flatten()
                    .any(|c| named(&c["function"]["name"])),
                first["finish_reason"] == "length",
            )
        }
    };
    Some(if asked {
        verdict(
            "tools",
            Some(true),
            "It works: the model answered and used the tool, so it can do tasks.",
        )
    } else if cut {
        verdict(
            "cut",
            None,
            "The model answers, but its answer was cut off before it came to the tool, so it is not known whether it can \
             use one. Try again, or give it a small task.",
        )
    } else {
        verdict(
            "no_tools",
            Some(false),
            "The model answers, but it didn't use the tool it was given, so it probably can't do tasks: an agent reads \
             files, changes them and runs commands with tools. Try again, or choose another model.",
        )
    })
}

/// A server's own words for what went wrong, short and on one line: `error.message` in most, `error`, `message` or
/// `detail` in others. The password (`unsaid`) is taken out while it is whole, before the words
/// are cut short.
fn own_words(body: &Value, unsaid: Option<&Password>) -> String {
    let words = [
        &body["error"]["message"],
        &body["error"],
        &body["message"],
        &body["detail"],
    ]
    .into_iter()
    .find_map(Value::as_str)
    .unwrap_or("");
    let line = words
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    let line = unsaid.map_or(line.clone(), |p| p.out_of(&line));
    if line.chars().count() <= MAX_QUOTE {
        return line;
    }
    line.chars().take(MAX_QUOTE).chain(['…']).collect()
}

#[cfg(test)]
mod tests {
    use super::super::tests::{nobodys_port, serve, serve_pages, serve_to};
    use super::*;

    const SHORT: Duration = Duration::from_millis(600);

    /// Somebody waits for the answer all along.
    fn ask(server: &ModelServer, api: Api, time: Duration) -> Verdict {
        super::ask(server, None, api, time, &|| false)
    }

    fn try_it(server: &ModelServer, api: Api, time: Duration) -> Value {
        super::try_it(server, None, api, time, &|| false)
    }

    /// A stand-in that says `start` and then nothing: the connection stays open until the other end ends it, which it
    /// then tells.
    fn begins(start: &'static str) -> (ModelServer, std::sync::mpsc::Receiver<()>) {
        let far = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = far.local_addr().unwrap().port();
        let (ended, told) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let (mut conn, _) = far.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = conn.read(&mut buf);
            let _ = conn.write_all(start.as_bytes());
            while conn.read(&mut buf).is_ok_and(|n| n > 0) {}
            let _ = ended.send(());
        });
        let server = ModelServer::parse(&format!("http://127.0.0.1:{port}"), "m").unwrap();
        (server, told)
    }

    /// The person closed the dialog: the question ends long before its time, and the server sees its connection end, so
    /// it can stop its work too.
    #[test]
    fn a_question_nobody_waits_for_ends_here_and_at_the_server() {
        let (server, ended) = begins("");
        let looks = AtomicUsize::new(0);
        let gone = || looks.fetch_add(1, Ordering::SeqCst) >= 2;
        let v = super::try_it(&server, None, Api::Chat, Duration::from_secs(3600), &gone);
        assert_eq!(v["result"], json!(LET_GO), "{v}");
        ended.recv_timeout(Duration::from_secs(20)).unwrap();
    }

    #[test]
    fn only_a_few_questions_go_on_at_once() {
        static HERE: AtomicUsize = AtomicUsize::new(0);
        let mut under_way: Vec<_> = (0..MAX_TRIES)
            .map(|_| Place::take(&HERE).unwrap())
            .collect();
        assert!(Place::take(&HERE).is_none());
        under_way.pop();
        assert!(
            Place::take(&HERE).is_some(),
            "one that ended gives its place back"
        );
    }

    fn chat(message: Value, end: &str) -> Value {
        json!({"object": "chat.completion", "choices": [{"index": 0, "message": message, "finish_reason": end}]})
    }

    fn result(api: Api, status: u16, body: Value) -> (&'static str, Option<bool>) {
        let v = judge(api, "m", status, Some(&body), None);
        (v.result, v.works)
    }

    #[test]
    fn a_model_that_asks_for_the_tool_can_do_tasks() {
        let call = json!({"role": "assistant", "content": null, "tool_calls": [{"id": "1", "type": "function",
            "function": {"name": "get_time", "arguments": "{\"city\":\"Paris\"}"}}]});
        assert_eq!(
            result(Api::Chat, 200, chat(call, "tool_calls")),
            ("tools", Some(true))
        );
        let use_it = json!({"type": "message", "stop_reason": "tool_use", "content": [{"type": "text", "text": "Let me look."},
            {"type": "tool_use", "id": "1", "name": "get_time", "input": {"city": "Paris"}}]});
        assert_eq!(result(Api::Messages, 200, use_it), ("tools", Some(true)));
    }

    #[test]
    fn a_model_without_tools_is_said_so() {
        let words = json!({"role": "assistant", "content": "It is noon in Paris."});
        assert_eq!(
            result(Api::Chat, 200, chat(words.clone(), "stop")),
            ("no_tools", Some(false))
        );
        // Cut off while it was still thinking: not known.
        assert_eq!(result(Api::Chat, 200, chat(words, "length")), ("cut", None));
        let said = json!({"type": "message", "stop_reason": "end_turn", "content": [{"type": "text", "text": "Noon."}]});
        assert_eq!(result(Api::Messages, 200, said), ("no_tools", Some(false)));
        // As Ollama, vLLM and llama.cpp refuse tools.
        for (status, why) in [
            (400, "registry.ollama.ai/library/gemma:2b does not support tools"),
            (400, "\"auto\" tool choice requires --enable-auto-tool-choice and --tool-call-parser to be set"),
            (500, "tools param requires --jinja flag"),
        ] {
            let v = judge(Api::Chat, "m", status, Some(&json!({"error": {"message": why}})), None);
            assert_eq!((v.result, v.works), ("tools_refused", Some(false)), "{why}");
            assert!(v.said.contains(why), "{}", v.said);
        }
    }

    #[test]
    fn what_else_is_wrong_is_said() {
        let error = |m: &str| json!({"error": {"message": m}});
        for (status, body, want) in [
            (401, error("Invalid API Key"), ("password", Some(false))),
            (403, json!({}), ("password", Some(false))),
            (503, error("Loading model"), ("loading", None)),
            (404, error("model 'm' not found"), ("no_model", Some(false))),
            (404, error("File Not Found"), ("no_api", Some(false))),
            (404, json!({"detail": "Not Found"}), ("no_api", Some(false))),
            (
                405,
                json!({"detail": "Method Not Allowed"}),
                ("no_api", Some(false)),
            ),
            (
                200,
                json!({"error": "Unexpected endpoint or method. (POST /v1/messages)"}),
                ("no_api", Some(false)),
            ),
            (500, error("out of memory"), ("refused", Some(false))),
            (200, json!({"choices": []}), ("no_answer", Some(false))),
            (200, json!({}), ("no_answer", Some(false))),
        ] {
            assert_eq!(
                result(Api::Messages, status, body.clone()),
                want,
                "{status} {body}"
            );
        }
        let v = judge(Api::Chat, "m", 200, None, None);
        assert_eq!((v.result, v.works), ("no_answer", Some(false)));
    }

    #[test]
    fn a_servers_own_words_are_short_and_on_one_line() {
        assert_eq!(
            own_words(&json!({"error": "a\n\tb\u{1b}[31m c"}), None),
            "a b [31m c"
        );
        let long = own_words(&json!({"detail": "é".repeat(5000)}), None);
        assert_eq!(long.chars().count(), MAX_QUOTE + 1);
        assert_eq!(own_words(&json!({"error": {"message": 4}}), None), "");
        // A password that lies across the cut is out before it: no part of it is left.
        let word = Password {
            word: "made-up-word-of-many-letters".into(),
            unencrypted: false,
        };
        for before in [MAX_QUOTE - 40, MAX_QUOTE - 8, MAX_QUOTE - 1] {
            let said = format!("{}{} is wrong", "é".repeat(before), word.word);
            let own = own_words(&json!({"error": said}), Some(&word));
            assert!(own.contains("é…") && !own.contains('m'), "{own}");
        }
    }

    /// The size is told after the question too: Ollama says it only of a model in memory, which the question loads.
    #[test]
    fn a_try_tells_the_size_the_server_says_now() {
        let call = json!({"content": [{"type": "tool_use", "name": "get_time", "input": {}}], "stop_reason": "tool_use"});
        let mut server = serve_pages(vec![
            ("/v1/messages", 200, "", call),
            (
                "/v1/models",
                200,
                "",
                json!({"object": "list", "data": [{"id": "qwen3:8b"}]}),
            ),
            (
                "/api/ps",
                200,
                "",
                json!({"models": [{"model": "qwen3:8b", "context_length": 32768}]}),
            ),
        ]);
        server.model = "qwen3:8b".into();
        let v = try_it(&server, Api::Messages, SERVER_TIME);
        assert_eq!(
            (&v["result"], &v["works"], &v["context"]),
            (&json!("tools"), &json!(true), &json!(32768)),
            "{v}"
        );
        // The stand-in has no chat API: a program that speaks it can't use this server.
        let v = try_it(&server, Api::Chat, SERVER_TIME);
        assert_eq!(v["result"], json!("no_api"), "{v}");
    }

    #[test]
    fn a_question_goes_with_the_password_and_its_verdict_never_holds_it() {
        const WORD: &str = "made-up-word";
        let error = json!({"error": {"message": format!("out of memory for {WORD}")}});
        let mut server = serve_to(WORD, vec![("/v1/chat/completions", 500, "", error)]);
        server.model = "m".into();
        let ask = |word: &str| {
            let password = Password::typed(word, &server, false).unwrap();
            super::try_it(&server, password.as_ref(), Api::Chat, SERVER_TIME, &|| {
                false
            })
        };
        assert_eq!(ask("")["result"], "password");
        let wrong = ask("not-it");
        assert_eq!(wrong["result"], "password_refused", "{wrong}");
        assert!(!wrong.to_string().contains("not-it"), "{wrong}");
        let v = ask(WORD);
        assert_eq!(v["result"], "refused", "{v}");
        assert!(
            v["said"]
                .as_str()
                .unwrap()
                .ends_with("“out of memory for …”"),
            "{v}"
        );
        // In plain HTTP it goes to this computer alone.
        for other in ["http://192.0.2.7:8000", "http://localhost.example.org:8000"] {
            let other = ModelServer::parse(other, "m").unwrap();
            assert!(Password::typed(WORD, &other, false)
                .err()
                .is_some_and(|why| why.contains("ssh -N -L")));
        }
        assert!(Password::typed("two words", &server, false).is_err());
    }

    #[test]
    fn a_server_that_is_silent_gone_or_something_else_is_said_so() {
        let silent = ask(&serve(None), Api::Chat, SHORT);
        assert_eq!((silent.result, silent.works), ("slow", None));
        // One that begins and does not finish in time is slow too, in a body or in its first line.
        for start in [
            "HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\n{\"choices\":",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n",
            "HTTP/1.1 404 Not Found\r\nContent-Length: 100\r\n\r\n",
            "HTT",
        ] {
            let (server, _hold) = begins(start);
            let v = ask(&server, Api::Chat, SHORT);
            assert_eq!((v.result, v.works), ("slow", None), "{start}");
        }
        // It answers at once, so the long time is never waited for: a busy machine must not make it a slow one.
        let noise = ask(&serve(Some("SSH-2.0-something\r\n")), Api::Chat, TRY_TIME);
        assert_eq!(noise.works, Some(false), "{noise:?}");
        let (_held, port) = nobodys_port();
        let mut down = serve(None);
        down.port = port;
        assert_eq!(ask(&down, Api::Chat, SHORT).result, "no_server");
    }
}
