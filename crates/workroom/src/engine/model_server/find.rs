//! Which model servers answer, and with which models: on this machine when the person presses "Look for one on this
//! computer" in the form that adds an account, or at the address they typed there ([`typed`]), so that nobody has to
//! type a model's name and a context size.
//!
//! - With no address only `127.0.0.1` is asked, at the ports in [`PLACES`], which the five usual programs take unless
//!   they are told another, and in [`NEAR`], where people put a second server or one beside another program. No other
//!   machine is asked and no other port is tried, and nothing is asked before the person presses.
//! - Each place is asked for its list of models (`GET /v1/models`, [`LIST_TIME`]), all of them at once, and one that
//!   gives a list is asked what it says of them ([`TELL_TIME`]).
//! - A server that wants a password (401 or 403) is told of too, and so is one that is still loading its model. In
//!   [`NEAR`] any program of the person's may want one, so there it is told of only when it says that it is a model
//!   server. What answers in any other way is no model server.
//! - The context size of a model is told only where the server says what it really gives. The most a model could take
//!   (Ollama's `/api/show`, LM Studio's `max_context_length`) is not that, and is not told.
//!
//! What comes back is text from outside: at most [`MAX_ANSWER`] of it is read, a name that no account could hold is
//! left out and counted, and at most [`MAX_FOUND`] names are told, with how many there are.

use agent::server::{model_ok, MAX_CONTEXT_TOKENS, MIN_CONTEXT_TOKENS};

use super::*;

mod typed;

/// The usual ports, by their makers' own documentation (read 2026-12-24): Ollama, LM Studio, vLLM, SGLang, and
/// llama.cpp's server, whose port was 8080 until October 2026 and is 9931 since; its older builds are still about.
const PLACES: [u16; 6] = [11434, 1234, 8080, 9931, 8000, 30000];
/// The ports next to vLLM's and llama.cpp's. One that nobody listens at refuses at once.
const NEAR: std::ops::RangeInclusive<u16> = 8001..=8099;
/// How long a place is given for its list of models, and after it for all that it says of them.
const LIST_TIME: Duration = Duration::from_secs(1);
const TELL_TIME: Duration = Duration::from_secs(1);
/// The most models told of one server.
const MAX_FOUND: usize = 500;
/// The most models a llama.cpp server is asked about one by one: a router's loaded ones, each in its memory.
const MAX_ASKED: usize = 8;

/// A model a server lists, and how many tokens the server says it gives a request to it.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Model {
    pub name: String,
    pub context: Option<u64>,
    /// The server has not loaded it, and says its size once it has.
    pub said_once_loaded: bool,
}

/// What a model server says of itself.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Found {
    /// Which program it is, where its answers say so.
    pub program: Option<&'static str>,
    /// It wants a password before it says anything.
    pub password: bool,
    /// It is still loading its model.
    pub loading: bool,
    pub models: Vec<Model>,
    /// How many more it lists that no account can use: those with a name an account can't hold (a file's path with a
    /// blank or a bracket, say), and those that only help a search: they make embeddings or rank results, and answer
    /// no question.
    pub unnameable: usize,
    pub embeddings: usize,
}

impl Engine {
    /// `POST /api/model-servers/find`: the model servers that answer on this machine, at the usual places and near them;
    /// with `{"base_url", "password"}` the one at that address alone, wherever it is and as a person types it
    /// ([`typed`]).
    pub fn find_model_servers(&self, body: &Value) -> R<Value> {
        let address = body["base_url"].as_str().unwrap_or("").trim();
        if !address.is_empty() {
            return self.find_typed(address, body);
        }
        let ports: Vec<u16> = ports()
            .into_iter()
            .filter(|port| !self.is_this_page("127.0.0.1", *port))
            .collect();
        Ok(json!({"servers": find(&ports)}))
    }
}

/// The ports to ask. A debug build can be told others (`WORKROOM_TEST_MODEL_PORTS`, with commas between), so that a
/// check finds its own stand-ins and nothing that runs on the machine.
fn ports() -> Vec<u16> {
    match test_hook!("WORKROOM_TEST_MODEL_PORTS") {
        Some(said) => said
            .split(',')
            .filter_map(|p| p.trim().parse().ok())
            .collect(),
        None => {
            let near = NEAR.filter(|port| !PLACES.contains(port));
            PLACES.into_iter().chain(near).collect()
        }
    }
}

/// Every one of these ports of `127.0.0.1` that a model server answers at, in their order.
fn find(ports: &[u16]) -> Vec<Value> {
    std::thread::scope(|scope| {
        let asked: Vec<_> = ports
            .iter()
            .map(|port| {
                scope.spawn(move || {
                    let server =
                        ModelServer::parse(&format!("http://127.0.0.1:{port}"), "any").ok()?;
                    let found = look(&server, None)?;
                    // Any program near the usual places may want a password: it is told of when it says what it is.
                    let usual = PLACES.contains(port) || !NEAR.contains(port);
                    (usual || !found.password || found.program.is_some())
                        .then(|| told(&server, found))
                })
            })
            .collect();
        asked
            .into_iter()
            .filter_map(|one| one.join().ok().flatten())
            .collect()
    })
}

/// A server as the page is told of it.
fn told(server: &ModelServer, found: Found) -> Value {
    json!({
        "base_url": server.base_url(),
        "program": found.program,
        "password": found.password,
        "loading": found.loading,
        "total": found.models.len(),
        "unnameable": found.unnameable,
        "embeddings": found.embeddings,
        "models": found.models.iter().take(MAX_FOUND).map(|m| json!({
            "name": m.name,
            "context": m.context,
            "said_once_loaded": m.said_once_loaded,
            "cloud": found.program == Some("Ollama") && in_the_cloud(&m.name),
        })).collect::<Vec<_>>(),
    })
}

/// Whether a model's name says that it only makes embeddings or ranks a search's results. Of the servers only LM Studio
/// says what a model is for: llama.cpp's server and Ollama list one like any other.
fn only_for_search(name: &str) -> bool {
    let name = name.to_lowercase();
    name.contains("embed") || name.contains("rerank")
}

/// Whether Ollama runs the model on its maker's servers and not on this machine: such a model's tag says so.
fn in_the_cloud(name: &str) -> bool {
    name.rsplit_once(':')
        .is_some_and(|(_, tag)| tag == "cloud" || tag.ends_with("-cloud"))
}

/// Why no model server was found at a place.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Nope {
    NoConn(NoConn),
    /// It took the connection and gave no answer in time.
    Silent,
    /// What answers speaks no HTTP, or none in plain: a server spoken to over TLS ends the connection or says so.
    NoHttp,
    /// It answers, with this status, as a model server doesn't.
    Other(u16),
}

/// What the server at this place says of itself now, asked with this password or none, or None when no model server
/// answers there. What was kept of it makes way for what it says now (`keep_newer`).
pub(super) fn look(server: &ModelServer, password: Option<&Password>) -> Option<Found> {
    look_in(server, password, LIST_TIME).ok()
}

/// [`look`], with this long for the list of models, and why there is no server.
fn look_in(
    server: &ModelServer,
    password: Option<&Password>,
    time: Duration,
) -> Result<Found, Nope> {
    forget(server);
    let get = |path: &str, until: Instant| {
        let conn = connect(server, password, until).map_err(Nope::NoConn)?;
        let place = server.place();
        ask_on(conn, password, &place, path, None, until, None, |_| true)
            .map(|answer| (answer.status, answer.text))
            .map_err(|why| match why {
                NoAnswer::Slow | NoAnswer::LetGo => Nope::Silent,
                NoAnswer::Closed | NoAnswer::NoHttp => Nope::NoHttp,
            })
    };
    let (status, answer) = get("/v1/models", Instant::now() + time)?;
    said_of(server, password, status, &answer, |path, until| {
        get(path, until).ok()
    })
    .ok_or(Nope::Other(status))
}

/// What a server says of itself, from its answer to the question for its models and to those that `get` asks it. None
/// when that is no model server's.
fn said_of(
    server: &ModelServer,
    password: Option<&Password>,
    status: u16,
    answer: &[u8],
    get: impl Fn(&str, Instant) -> Option<(u16, Vec<u8>)>,
) -> Option<Found> {
    split_answer(answer)?;
    let llama = is_llama(answer);
    let mut found = Found {
        program: llama.then_some("llama.cpp"),
        ..Found::default()
    };
    match status {
        401 | 403 => {
            found.password = true;
            return Some(found);
        }
        503 if json_in(answer).is_some_and(|v| says_loading(&v)) => {
            found.loading = true;
            return Some(found);
        }
        200..=299 => {}
        _ => return None,
    }
    let mut listed = entries(&json_in(answer)?)?;
    let owner = |who: &str| listed.iter().any(|(_, m)| m["owned_by"] == who);
    let (vllm, llama) = (owner("vllm"), llama || owner("llamacpp"));
    let all = listed.len();
    listed.retain(|(name, _)| model_ok(name).is_ok());
    found.unnameable = all - listed.len();
    let nameable = listed.len();
    listed.retain(|(name, _)| !only_for_search(name));
    found.embeddings = nameable - listed.len();
    found.models = listed
        .iter()
        .map(|(name, m)| Model {
            name: name.clone(),
            context: size(&m["max_model_len"]),
            said_once_loaded: false,
        })
        .collect();
    if vllm {
        found.program = Some("vLLM");
        return Some(found);
    }
    let until = Instant::now() + TELL_TIME;
    if llama {
        found.program = Some("llama.cpp");
        ask_llama(server, password, &listed, &mut found, until);
        return Some(found);
    }
    let answers = |path: &str| {
        let (status, answer) = get(path, until)?;
        (200..300)
            .contains(&status)
            .then(|| json_in(&answer))
            .flatten()
    };
    if let Some(running) = answers("/api/ps").and_then(|v| ollama_sizes(&v)) {
        found.program = Some("Ollama");
        for m in &mut found.models {
            let loaded = running.get(untagged(&m.name));
            m.context = loaded.copied().flatten();
            m.said_once_loaded = loaded.is_none() && !in_the_cloud(&m.name);
        }
    } else if let Some(studio) = answers("/api/v1/models").and_then(|v| studio_sizes(&v)) {
        found.program = Some("LM Studio");
        found.models.retain(|m| !studio.not_chat.contains(&m.name));
        found.embeddings += listed.len() - found.models.len();
        for m in &mut found.models {
            let loaded = studio.sizes.get(&m.name);
            m.context = loaded.copied().flatten();
            m.said_once_loaded = loaded.is_none();
        }
    }
    Some(found)
}

/// The entries of a `/v1/models` answer by name, each name once. None when the answer is no list of models; an empty
/// list is one (an Ollama with no model yet says `"data": null`).
fn entries(v: &Value) -> Option<Vec<(String, Value)>> {
    let list = match &v["data"] {
        Value::Array(list) => list.as_slice(),
        Value::Null if v["object"] == "list" => &[],
        _ => return None,
    };
    let mut had = HashSet::new();
    let named: Vec<(String, Value)> = list
        .iter()
        .filter_map(|m| Some((m["id"].as_str()?.to_string(), m.clone())))
        .collect();
    if named.is_empty() && !list.is_empty() {
        return None;
    }
    Some(
        named
            .into_iter()
            .filter(|(name, _)| had.insert(name.clone()))
            .collect(),
    )
}

/// A context size an account could hold, else none.
fn size(v: &Value) -> Option<u64> {
    v.as_u64()
        .filter(|n| (u64::from(MIN_CONTEXT_TOKENS)..=u64::from(MAX_CONTEXT_TOKENS)).contains(n))
}

/// Whether an error says that the model is still being loaded, as llama.cpp's server does until it is ready.
pub(super) fn says_loading(v: &Value) -> bool {
    v["error"]["message"]
        .as_str()
        .is_some_and(|m| m.to_lowercase().contains("loading model"))
}

/// llama.cpp's server says the room it gives each request of a model it has loaded (`GET /props`), and that answer is
/// the one that is kept of it. A router lists the models it has not loaded too; of these it says nothing. An older
/// build with a password gives its list to anyone and refuses this: it is then a server that wants a password.
fn ask_llama(
    server: &ModelServer,
    password: Option<&Password>,
    listed: &[(String, Value)],
    found: &mut Found,
    until: Instant,
) {
    let loaded = |m: &Value| {
        let status = &m["status"]["value"];
        status.is_null() || status == "loaded"
    };
    for (m, (_, entry)) in found.models.iter_mut().zip(listed) {
        m.said_once_loaded = !loaded(entry);
    }
    let loaded = listed.iter().filter(|(_, m)| loaded(m));
    for (name, _) in loaded.take(MAX_ASKED) {
        let one = ModelServer {
            model: name.clone(),
            ..server.clone()
        };
        let asked = Instant::now();
        let Some((status, said)) = props_until(&one, password, until) else {
            return;
        };
        if matches!(status, 401 | 403) {
            found.password = true;
            found.models.clear();
            return;
        }
        if let Some(m) = found.models.iter_mut().find(|m| &m.name == name) {
            m.context = said
                .as_ref()
                .and_then(|p| size(&p["default_generation_settings"]["n_ctx"]));
        }
        if let Some(said) = said {
            keep_newer(&one, asked, Ok(said));
        }
    }
}

/// A model's name as Ollama compares it: `qwen3:latest` is `qwen3`.
fn untagged(name: &str) -> &str {
    name.strip_suffix(":latest").unwrap_or(name)
}

/// The models Ollama has in memory with the room it gives each, from its `GET /api/ps` (an older one names no room).
/// None when this is no such answer.
fn ollama_sizes(v: &Value) -> Option<HashMap<String, Option<u64>>> {
    Some(
        v["models"]
            .as_array()?
            .iter()
            .filter_map(|m| {
                let name = m["model"].as_str().or(m["name"].as_str())?;
                Some((untagged(name).to_string(), size(&m["context_length"])))
            })
            .collect(),
    )
}

/// What LM Studio's own list says (`GET /api/v1/models`).
struct Studio {
    /// The models that answer no chat: those that make embeddings.
    not_chat: HashSet<String>,
    /// The room each loaded model gives, by the model's key and by the name of its copy in memory. None where two
    /// copies of one model differ.
    sizes: HashMap<String, Option<u64>>,
}

fn studio_sizes(v: &Value) -> Option<Studio> {
    let list = v["models"].as_array()?;
    let mut studio = Studio {
        not_chat: HashSet::new(),
        sizes: HashMap::new(),
    };
    for m in list {
        let key = m["key"].as_str()?;
        if m["type"].as_str().is_some_and(|t| t != "llm") {
            studio.not_chat.insert(key.to_string());
        }
        for copy in m["loaded_instances"].as_array().into_iter().flatten() {
            let gives = size(&copy["config"]["context_length"]);
            if let Some(id) = copy["id"].as_str().filter(|id| *id != key) {
                studio.sizes.insert(id.to_string(), gives);
            }
            studio
                .sizes
                .entry(key.to_string())
                .and_modify(|had| {
                    if *had != gives {
                        *had = None;
                    }
                })
                .or_insert(gives);
        }
    }
    Some(studio)
}

#[cfg(test)]
mod tests {
    use super::super::tests::{nobodys_port, serve_pages, serve_to, Pages};
    use super::*;

    const LLAMA: &str = "Server: llama.cpp\r\n";

    fn names(found: &Found) -> Vec<(&str, Option<u64>)> {
        found
            .models
            .iter()
            .map(|m| (m.name.as_str(), m.context))
            .collect()
    }

    #[test]
    fn the_ports_asked_are_the_usual_ones_and_those_near_them() {
        assert_eq!(PLACES, [11434, 1234, 8080, 9931, 8000, 30000]);
        let asked = ports();
        assert_eq!(asked[..6], PLACES, "the usual ones are told first");
        assert!(asked.contains(&8002) && asked.contains(&8010));
        let each: HashSet<u16> = asked.iter().copied().collect();
        assert_eq!((each.len(), asked.len()), (104, 104), "each port once");
    }

    /// A stand-in at one of the ports near the usual ones, whichever is free.
    fn near(status: u16, head: &'static str, body: &'static str) -> u16 {
        let door = NEAR
            .rev()
            .find_map(|port| std::net::TcpListener::bind(("127.0.0.1", port)).ok())
            .expect("a free port from 8001 to 8099");
        let port = door.local_addr().unwrap().port();
        std::thread::spawn(move || {
            for mut conn in door.incoming().flatten() {
                let _ = conn.read(&mut [0u8; 1024]);
                let _ = conn.write_all(
                    format!(
                        "HTTP/1.1 {status} X\r\n{head}Content-Length: {}\r\n\r\n{body}",
                        body.len()
                    )
                    .as_bytes(),
                );
            }
        });
        port
    }

    #[test]
    fn a_server_near_the_usual_ports_is_found_and_a_program_with_a_password_there_is_not() {
        let list = r#"{"data": [{"id": "m", "owned_by": "vllm", "max_model_len": 40960}]}"#;
        let refusal = r#"{"error": "Unauthorized"}"#;
        let there = near(200, "", list);
        let other = near(401, "Server: Jetty\r\n", refusal);
        let locked = near(401, LLAMA, refusal);
        let found = find(&[there, other, locked]);
        let at = |port: u16| json!(format!("http://127.0.0.1:{port}"));
        assert_eq!(found.len(), 2, "{found:?}");
        assert_eq!(
            (&found[0]["base_url"], &found[0]["program"]),
            (&at(there), &json!("vLLM"))
        );
        assert_eq!(
            (&found[1]["base_url"], &found[1]["password"]),
            (&at(locked), &json!(true))
        );
    }

    #[test]
    fn llama_cpp_says_the_room_of_the_model_it_serves() {
        let server = serve_pages(vec![
            (
                "/v1/models",
                200,
                LLAMA,
                json!({"object": "list", "data": [{"id": "qwen3-coder", "owned_by": "llamacpp",
                    "meta": {"n_ctx_train": 262144}}]}),
            ),
            (
                "/props?model=qwen3-coder&autoload=false",
                200,
                LLAMA,
                json!({"total_slots": 2, "default_generation_settings": {"n_ctx": 131072}}),
            ),
        ]);
        let found = look(&server, None).unwrap();
        assert_eq!(found.program, Some("llama.cpp"));
        assert_eq!(names(&found), [("qwen3-coder", Some(131_072))]);
        // What it said is what tasks go by from now on.
        let one = ModelServer {
            model: "qwen3-coder".into(),
            ..server
        };
        assert_eq!(
            known_props(&one)
                .as_deref()
                .map(|said| (share_of(said), room_of(said))),
            Some((Some(2), Some(131_072)))
        );
    }

    /// A router lists what it could load; only what is loaded is asked about.
    #[test]
    fn a_llama_cpp_router_is_asked_about_its_loaded_models_only() {
        let server = serve_pages(vec![
            (
                "/v1/models",
                200,
                LLAMA,
                json!({"data": [{"id": "ggml-org/a+b", "status": {"value": "loaded"}},
                    {"id": "c", "status": {"value": "unloaded"}}]}),
            ),
            (
                "/props?model=ggml-org/a%2Bb&autoload=false",
                200,
                LLAMA,
                json!({"total_slots": 1, "default_generation_settings": {"n_ctx": 8192}}),
            ),
            (
                "/props?model=c&autoload=false",
                200,
                LLAMA,
                json!({"total_slots": 1, "default_generation_settings": {"n_ctx": 4096}}),
            ),
        ]);
        assert_eq!(
            names(&look(&server, None).unwrap()),
            [("ggml-org/a+b", Some(8192)), ("c", None)]
        );
    }

    #[test]
    fn vllm_says_its_size_in_its_list() {
        let server = serve_pages(vec![(
            "/v1/models",
            200,
            "Server: uvicorn\r\n",
            json!({"object": "list", "data": [
                {"id": "Qwen/Qwen3-8B", "owned_by": "vllm", "max_model_len": 40960},
                {"id": "my-lora", "owned_by": "vllm", "max_model_len": null}]}),
        )]);
        let found = look(&server, None).unwrap();
        assert_eq!(found.program, Some("vLLM"));
        assert_eq!(
            names(&found),
            [("Qwen/Qwen3-8B", Some(40960)), ("my-lora", None)]
        );
    }

    #[test]
    fn ollama_says_the_size_of_a_model_in_memory_only() {
        let server = serve_pages(vec![
            (
                "/v1/models",
                200,
                "",
                json!({"object": "list", "data": [{"id": "qwen3:latest", "owned_by": "library"},
                    {"id": "gemma4:12b", "owned_by": "library"}, {"id": "big:480b-cloud", "owned_by": "library"}]}),
            ),
            (
                "/api/ps",
                200,
                "",
                json!({"models": [{"name": "qwen3:latest", "model": "qwen3:latest", "context_length": 32768}]}),
            ),
        ]);
        let found = look(&server, None).unwrap();
        assert_eq!(found.program, Some("Ollama"));
        assert_eq!(
            names(&found),
            [
                ("qwen3:latest", Some(32768)),
                ("gemma4:12b", None),
                ("big:480b-cloud", None)
            ]
        );
        let page = told(&server, found);
        let cloud: Vec<_> = page["models"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| m["cloud"].clone())
            .collect();
        assert_eq!(cloud, [json!(false), json!(false), json!(true)]);
    }

    /// An Ollama that was just installed: it is there, and has no model yet.
    #[test]
    fn a_server_with_no_model_yet_is_found() {
        let server = serve_pages(vec![
            (
                "/v1/models",
                200,
                "",
                json!({"object": "list", "data": null}),
            ),
            ("/api/ps", 200, "", json!({"models": []})),
        ]);
        let found = look(&server, None).unwrap();
        assert_eq!((found.program, found.models.len()), (Some("Ollama"), 0));
    }

    /// LM Studio answers an address it does not know with 200 and an error, so `/api/ps` says nothing here.
    #[test]
    fn lm_studio_says_the_size_of_a_loaded_model_and_which_ones_chat() {
        let server = serve_pages(vec![
            (
                "/v1/models",
                200,
                "",
                json!({"object": "list", "data": [{"id": "qwen/qwen3", "owned_by": "organization_owner"},
                    {"id": "twice"}, {"id": "not-loaded"}, {"id": "nomic-embed"}]}),
            ),
            (
                "/api/ps",
                200,
                "",
                json!({"error": "Unexpected endpoint or method. (GET /api/ps)"}),
            ),
            (
                "/api/v1/models",
                200,
                "",
                json!({"models": [
                    {"type": "llm", "key": "qwen/qwen3", "max_context_length": 262144,
                     "loaded_instances": [{"id": "qwen/qwen3", "config": {"context_length": 16384}}]},
                    {"type": "llm", "key": "twice", "loaded_instances": [
                        {"id": "twice", "config": {"context_length": 4096}},
                        {"id": "twice:2", "config": {"context_length": 8192}}]},
                    {"type": "llm", "key": "not-loaded", "max_context_length": 131072, "loaded_instances": []},
                    {"type": "embedding", "key": "nomic-embed", "loaded_instances": []}]}),
            ),
        ]);
        let found = look(&server, None).unwrap();
        assert_eq!(found.program, Some("LM Studio"));
        assert_eq!(
            names(&found),
            [
                ("qwen/qwen3", Some(16384)),
                ("twice", None),
                ("not-loaded", None)
            ],
            "the most a model could take is not what the server gives"
        );
    }

    /// vLLM with a password refuses its list and answers `/health`; an older llama.cpp gives the list and refuses the
    /// rest. Neither is as if nothing answered.
    #[test]
    fn a_server_that_asks_for_a_password_is_found() {
        for status in [401, 403] {
            let server = serve_pages(vec![
                ("/health", 200, "", json!({})),
                ("/v1/models", status, "", json!({"error": "Unauthorized"})),
            ]);
            let found = look(&server, None).unwrap();
            assert!(found.password && found.models.is_empty(), "{found:?}");
        }
        let older = serve_pages(vec![
            ("/v1/models", 200, LLAMA, json!({"data": [{"id": "m"}]})),
            (
                "/props?model=m&autoload=false",
                401,
                LLAMA,
                json!({"error": {"message": "Invalid API Key"}}),
            ),
        ]);
        let found = look(&older, None).unwrap();
        assert!(found.password && found.models.is_empty(), "{found:?}");
        assert_eq!(found.program, Some("llama.cpp"));
        // Asked again with the password, it says what it has.
        let vllm = serve_to(
            "made-up-word",
            vec![(
                "/v1/models",
                200,
                "",
                json!({"data": [{"id": "qwen", "owned_by": "vllm", "max_model_len": 40960}]}),
            )],
        );
        assert!(look(&vllm, None).unwrap().password);
        let password = Password::typed("made-up-word", &vllm).unwrap();
        let found = look(&vllm, password.as_ref()).unwrap();
        assert_eq!(names(&found), [("qwen", Some(40_960))]);
        assert_eq!((found.program, found.password), (Some("vLLM"), false));
    }

    #[test]
    fn a_server_that_loads_its_model_is_found() {
        let server = serve_pages(vec![(
            "/v1/models",
            503,
            LLAMA,
            json!({"error": {"message": "Loading model", "type": "unavailable_error", "code": 503}}),
        )]);
        assert!(look(&server, None).unwrap().loading);
    }

    #[test]
    fn what_is_no_model_server_is_not_told() {
        let nothing: Vec<Pages> = vec![
            // Another program's page, an error, and JSON that is no list of models.
            vec![("/v1/models", 404, "", json!({}))],
            vec![("/v1/models", 503, "", json!({"error": "try later"}))],
            vec![("/v1/models", 200, "", json!({"data": "many"}))],
            vec![("/v1/models", 200, "", json!({"data": [1, {"name": 2}]}))],
            vec![("/v1/models", 200, "", json!("<html>"))],
        ];
        for pages in nothing {
            let said = pages[0].3.clone();
            assert_eq!(look(&serve_pages(pages), None), None, "{said}");
        }
        for raw in [
            "SSH-2.0-something\r\n",
            "HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\n<html>",
            "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\nzz\r\n",
        ] {
            assert_eq!(
                look(&super::super::tests::serve(Some(raw)), None),
                None,
                "{raw}"
            );
        }
    }

    /// The silent ones are asked beside the others, so they hold none of them back: the one that answers does so only
    /// once all three silent ones have been asked, which one after another could not come to pass in its second.
    #[test]
    fn those_that_never_answer_hold_nothing_back() {
        let listen = || std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = |l: &std::net::TcpListener| l.local_addr().unwrap().port();
        let silent = [listen(), listen(), listen()];
        let ports: Vec<u16> = silent.iter().map(port).collect();
        let there = listen();
        let base_url = format!("http://127.0.0.1:{}", port(&there));
        let (_held, nobody) = nobodys_port();
        let order = [ports[0], nobody, port(&there), ports[1], ports[2]];
        std::thread::spawn(move || {
            let (mut conn, _) = there.accept().unwrap();
            let _ = conn.read(&mut [0u8; 1024]);
            // Held open to the end of the test, with never a word.
            let _held: Vec<_> = silent.iter().map(|l| l.accept().unwrap()).collect();
            let body = r#"{"data": [{"id": "m"}]}"#;
            let head = format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", body.len());
            let _ = conn.write_all((head + body).as_bytes());
            // What it says of itself is asked next, and gets a refusal.
            for mut conn in there.incoming().flatten() {
                let _ = conn.read(&mut [0u8; 1024]);
                let _ = conn.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
            }
        });
        let found = find(&order);
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0]["base_url"], json!(base_url));
        assert_eq!(
            (&found[0]["program"], &found[0]["total"]),
            (&Value::Null, &json!(1))
        );
    }

    #[test]
    fn a_long_list_is_cut_and_counted_and_a_name_no_account_could_hold_is_left_out() {
        let mut data: Vec<Value> = (0..600).map(|n| json!({"id": format!("m{n}")})).collect();
        data.push(json!({"id": "m0"}));
        data.push(json!({"id": "<b>bold</b> name"}));
        data.push(json!({"id": "m".repeat(5000)}));
        let server = serve_pages(vec![("/v1/models", 200, "", json!({"data": data}))]);
        let page = told(&server, look(&server, None).unwrap());
        assert_eq!(page["total"], json!(600));
        assert_eq!(page["models"].as_array().unwrap().len(), MAX_FOUND);
        assert_eq!(page["unnameable"], json!(2));
    }

    /// A server that lists models none of which an account can use is not one with no model: what it lists is counted.
    #[test]
    fn a_server_with_no_model_to_use_says_what_it_has() {
        let paths = serve_pages(vec![(
            "/v1/models",
            200,
            LLAMA,
            json!({"data": [{"id": "/models/My Model (Q4).gguf", "owned_by": "llamacpp"}]}),
        )]);
        let found = look(&paths, None).unwrap();
        assert_eq!(found.program, Some("llama.cpp"));
        assert_eq!((found.models.len(), found.unnameable), (0, 1));
        let embed = serve_pages(vec![
            (
                "/v1/models",
                200,
                "",
                json!({"data": [{"id": "nomic-embed"}, {"id": "bge-m3"}]}),
            ),
            (
                "/api/v1/models",
                200,
                "",
                json!({"models": [{"type": "embedding", "key": "nomic-embed"},
                    {"type": "embedding", "key": "bge-m3"}]}),
            ),
        ]);
        let found = look(&embed, None).unwrap();
        assert_eq!(found.program, Some("LM Studio"));
        assert_eq!(
            (found.models.len(), found.unnameable, found.embeddings),
            (0, 0, 2)
        );
        // Another program does not say what its models are for: their names do.
        let named = serve_pages(vec![(
            "/v1/models",
            200,
            LLAMA,
            json!({"data": [{"id": "Qwen3-Embedding-0.6B"}, {"id": "bge-reranker-v2-m3"}, {"id": "qwen3-coder"}]}),
        )]);
        let found = look(&named, None).unwrap();
        assert_eq!(names(&found), [("qwen3-coder", None)]);
        assert_eq!((found.unnameable, found.embeddings), (0, 2));
    }

    /// Where the size is not said, it is told whether it will be once the model is loaded.
    #[test]
    fn a_model_not_loaded_says_its_size_later() {
        let later = |found: Found| -> Vec<bool> {
            found.models.iter().map(|m| m.said_once_loaded).collect()
        };
        let ollama = serve_pages(vec![
            (
                "/v1/models",
                200,
                "",
                json!({"data": [{"id": "in-memory"}, {"id": "older"}, {"id": "on-disk"}, {"id": "far:cloud"}]}),
            ),
            (
                "/api/ps",
                200,
                "",
                json!({"models": [{"model": "in-memory:latest", "context_length": 4096}, {"model": "older"}]}),
            ),
        ]);
        assert_eq!(
            later(look(&ollama, None).unwrap()),
            [false, false, true, false]
        );
        let router = serve_pages(vec![(
            "/v1/models",
            200,
            LLAMA,
            json!({"data": [{"id": "a", "status": {"value": "unloaded"}}, {"id": "b"}]}),
        )]);
        assert_eq!(later(look(&router, None).unwrap()), [true, false]);
    }

    /// Any program can answer 401 at such a port: only one that says it is a model server is named one.
    #[test]
    fn a_password_alone_does_not_make_a_model_server() {
        let locked = |head: &'static str| {
            let server = serve_pages(vec![("/v1/models", 401, head, json!({}))]);
            told(&server, look(&server, None).unwrap())["program"].clone()
        };
        assert_eq!(locked("Server: Jetty\r\n"), Value::Null);
        assert_eq!(locked(LLAMA), json!("llama.cpp"));
    }

    #[test]
    fn a_size_no_account_could_hold_is_no_size() {
        for (said, want) in [
            (json!(1024), Some(1024)),
            (json!(10_000_000), Some(10_000_000)),
            (json!(1023), None),
            (json!(0), None),
            (json!(-1), None),
            (json!(10_000_001), None),
            (json!("32768"), None),
        ] {
            assert_eq!(size(&said), want, "{said}");
        }
    }

    /// The person started the server again with other settings and looked for it: what was kept of it is gone, under
    /// each name of this machine, and another server's is not.
    #[test]
    fn looking_puts_the_newer_answer_in_the_kept_place() {
        let server = serve_pages(vec![
            ("/v1/models", 200, LLAMA, json!({"data": [{"id": "new"}]})),
            (
                "/props?model=new&autoload=false",
                200,
                LLAMA,
                json!({"total_slots": 4}),
            ),
        ]);
        let as_model = |host: &str, model: &str| ModelServer {
            host: host.into(),
            model: model.into(),
            ..server.clone()
        };
        let old = Some(json!({"total_slots": 1}));
        let recent = Duration::from_secs(5);
        let (new, before, by_name) = (
            as_model("127.0.0.1", "new"),
            as_model("127.0.0.1", "before"),
            as_model("localhost", "new"),
        );
        let mut other = as_model("127.0.0.1", "new");
        other.port = 1;
        for s in [&new, &before, &by_name, &other] {
            said_before(s, recent, old.clone());
        }
        look(&server, None).unwrap();
        let slots = |s: &ModelServer| known_props(s).as_deref().and_then(share_of);
        assert_eq!(slots(&new), Some(4));
        assert_eq!(
            (slots(&before), slots(&by_name)),
            (None, None),
            "asked again when needed"
        );
        assert_eq!(slots(&other), Some(1));
    }
}
