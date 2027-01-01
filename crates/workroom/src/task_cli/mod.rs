//! `workroom task`: start, follow and finish tasks from a terminal or a script (docs/task-command.md).
//!
//! It holds no logic of a task's: each command is a request or two to the Workroom that runs on this machine
//! (`client.rs`), which does what the page's own button does, by the same rules and with the same entry in the record.
//! Words for a person by default (`said.rs`); with `--json`, one JSON value on standard output, and a refusal as
//! `{"error": WORDS}` on standard error.

use std::io::{IsTerminal, Read, Write};
use std::path::Path;
use std::process::ExitCode;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::engine::whose_move::{self, Driver};

pub(crate) mod client;
mod keep;
pub(crate) mod said;
mod stop;
mod words;

use client::{Client, Refused};
use said::text;
use words::Given;

/// How long a wait goes on asking while nothing answers: a Workroom that starts again comes back sooner.
const COMES_BACK: Duration = Duration::from_secs(60);
/// How long one request of a wait is held by Workroom, in seconds.
const HELD: u64 = 45;

/// Why a command did not do what was asked.
enum Fault {
    /// It was called wrongly: exit code 2.
    Wrong(String),
    /// It could not be done: exit code 1.
    Failed(String),
    /// The time of a wait ran out while the task could not be read during an update: exit code 4.
    TimeIsUp(String),
}

impl From<Refused> for Fault {
    fn from(r: Refused) -> Fault {
        Fault::Failed(r.why())
    }
}

type Done = Result<u8, Fault>;

/// A command: its name, the words after it, the options that take a value, those that stand alone, and what runs it.
struct Command {
    name: &'static str,
    usage: &'static str,
    valued: &'static [&'static str],
    switches: &'static [&'static str],
    run: fn(&Client, &Given) -> Done,
}

const COMMANDS: &[Command] = &[
    Command {
        name: "start",
        usage: "TEXT | - | --file FILE  [--project NAME|FOLDER|ID] [--title TITLE] [--agent AGENT] [--model MODEL] [--workflow WORKFLOW] [--after TASK,TASK] [--anyway]\n           or: --idea N [TEXT | - | --file FILE] [--title TITLE] [--project NAME|FOLDER|ID] [--anyway]",
        valued: &[
            "--idea",
            "--file",
            "--project",
            "--title",
            "--agent",
            "--model",
            "--workflow",
            "--after",
        ],
        switches: &["--anyway"],
        run: start,
    },
    Command {
        name: "ideas",
        usage: "[--project NAME|FOLDER|ID]",
        valued: &["--project"],
        switches: &[],
        run: ideas,
    },
    Command {
        name: "list",
        usage: "[--project NAME|FOLDER|ID] [--all]",
        valued: &["--project"],
        switches: &["--all"],
        run: list,
    },
    Command {
        name: "show",
        usage: "TASK",
        valued: &[],
        switches: &[],
        run: show,
    },
    Command {
        name: "wait",
        usage: "TASK [--timeout SECONDS]",
        valued: &["--timeout"],
        switches: &[],
        run: wait,
    },
    Command {
        name: "times",
        usage: "TASK",
        valued: &[],
        switches: &[],
        run: times,
    },
    Command {
        name: "send",
        usage: "TASK TEXT | - | --file FILE  [--anyway]",
        valued: &["--file"],
        switches: &["--anyway"],
        run: send,
    },
    Command {
        name: "answer",
        usage: "TASK ANSWER... | - | --file FILE | --allow | --deny [--message WHY]  [--request N] [--anyway]",
        valued: &["--message", "--request", "--file"],
        switches: &["--allow", "--deny", "--anyway"],
        run: answer,
    },
    Command {
        name: "choose",
        usage: "TASK WORD [TEXT | - | --file FILE] [--anyway]",
        valued: &["--file"],
        switches: &["--anyway"],
        run: choose,
    },
    Command {
        name: "move",
        usage: "TASK STEP | --again  [TEXT | - | --file FILE] [--anyway]",
        valued: &["--file"],
        switches: &["--again", "--anyway"],
        run: move_to,
    },
    Command {
        name: "update",
        usage: "TASK",
        valued: &[],
        switches: &[],
        run: update,
    },
    Command {
        name: "keep",
        usage: "TASK mine|agent|both | [--] FILE=mine|agent|both...",
        valued: &[],
        switches: &[],
        run: keep::keep,
    },
    Command {
        name: "check",
        usage: "TASK [--stop]",
        valued: &[],
        switches: &["--stop"],
        run: check,
    },
    Command {
        name: "stop",
        usage: "TASK",
        valued: &[],
        switches: &[],
        run: stop::stop,
    },
    Command {
        name: "finish",
        usage: "TASK [--head COMMIT] [--save-draft FILE | --online REPOSITORY [--draft NAME | --title T --text-file F]] [--anyway]",
        valued: &["--head", "--save-draft", "--online", "--draft", "--title", "--text-file"],
        switches: &["--anyway"],
        run: finish,
    },
    Command {
        name: "done",
        usage: "TASK",
        valued: &[],
        switches: &[],
        run: done,
    },
    Command {
        name: "hand-over",
        usage: "TASK [--why TEXT] [--anyway]",
        valued: &["--why"],
        switches: &["--anyway"],
        run: hand_over,
    },
];

/// The name of whoever calls, for a script that sets it once for all its calls.
const DRIVER_VAR: &str = "WORKROOM_DRIVER";

/// Who calls: the name given with `--as` or in `WORKROOM_DRIVER`; without one, a person where a terminal is, else a
/// script. Nothing else is guessed.
fn driver(named: Option<&str>) -> Result<Driver, String> {
    let var = std::env::var(DRIVER_VAR).ok();
    let var = var.as_deref().filter(|n| !n.trim().is_empty());
    match named.or(var) {
        Some(name) => whose_move::named(name),
        None if std::io::stdin().is_terminal()
            || std::io::stdout().is_terminal()
            || std::io::stderr().is_terminal() =>
        {
            Ok(Driver::Person)
        }
        None => Ok(Driver::Script),
    }
}

fn usage() -> String {
    let lines: Vec<String> = COMMANDS
        .iter()
        .map(|c| format!("workroom task {} {}", c.name, c.usage))
        .collect();
    format!(
        "usage: {}\n\
         Each also takes --json (print JSON), --port N (the page's port, when it is not the settings' one) and\n\
         --as NAME (who calls, or {DRIVER_VAR}: what a script starts waits for NAME, not for you, while NAME calls).\n\
         TEXT of - is read from standard input. `wait` ends with 0 when the work is there, 3 when it needs an\n\
         answer, 4 when the time is up, 1 when it went wrong. More: docs/task-command.md",
        lines.join("\n       ")
    )
}

/// `workroom task`.
pub fn main(args: &[String]) -> ExitCode {
    if args.iter().take(2).any(|a| a == "-h" || a == "--help") {
        println!("{}", usage());
        return ExitCode::SUCCESS;
    }
    let Some(command) = args
        .first()
        .and_then(|name| COMMANDS.iter().find(|c| c.name == name))
    else {
        return crate::cmdline::usage(&usage());
    };
    let valued = [command.valued, &["--port", "--as"]].concat();
    let switches = [command.switches, &["--json"]].concat();
    let done = Given::read(&args[1..], &valued, &switches)
        .map_err(Fault::Wrong)
        .and_then(|given| {
            let driver = driver(given.value("--as")).map_err(Fault::Wrong)?;
            let client = Client::new(given.value("--port"))
                .map_err(Fault::Failed)?
                .driven_by(&driver);
            (command.run)(&client, &given)
        });
    let (why, code) = match done {
        Ok(code) => return ExitCode::from(code),
        Err(Fault::Wrong(why)) => (
            format!(
                "{why}\nusage: workroom task {} {}",
                command.name, command.usage
            ),
            crate::cmdline::CALLED_WRONGLY,
        ),
        Err(Fault::Failed(why)) => (why, 1),
        Err(Fault::TimeIsUp(why)) => (why, said::TIME_IS_UP),
    };
    // Also where the words could not be read whole: a program that asked for JSON gets it.
    if args.iter().any(|a| a == "--json") {
        eprintln!("{}", json!({ "error": why }));
    } else {
        eprintln!("workroom task {}: {why}", command.name);
    }
    ExitCode::from(code)
}

fn print(given: &Given, value: &Value, words: impl FnOnce() -> String) {
    if given.on("--json") {
        println!("{value:#}");
    } else {
        print!("{}", words());
    }
}

/// The end of a command once Workroom has answered that the thing is done: `read` is the task as it stands after it, for
/// `words`. Where that could not be read, it says what it `did` and why there is no more. That is never a failure: a
/// script would do the thing again. `answered` holds the keys that come from the action itself.
fn print_done(
    given: &Given,
    id: i64,
    read: Result<Value, Refused>,
    mut answered: Value,
    did: &str,
    words: impl FnOnce(&Value) -> String,
) -> Done {
    match read {
        Ok(mut status) => {
            for (key, value) in answered.as_object().into_iter().flatten() {
                status[key] = value.clone();
            }
            print(given, &status, || words(&status));
        }
        Err(refused) => {
            let why = refused.why();
            answered["id"] = json!(id);
            answered["not_read"] = json!(why);
            print(given, &answered, || said::not_read(id, did, &why));
        }
    }
    Ok(0)
}

/// The text a command is given: a word, `-` for standard input, or the file of `--file`. Exactly one of them.
fn text_of(given: &Given, word: Option<&String>) -> Result<String, Fault> {
    let text = match (word, given.value("--file")) {
        (Some(_), Some(_)) => {
            return Err(Fault::Wrong("a text or --file, not both".into()));
        }
        (None, None) => {
            return Err(Fault::Wrong(
                "say what to do: a text, - for standard input, or --file FILE".into(),
            ))
        }
        (Some(word), None) if word != "-" => word.clone(),
        (None, Some(file)) if file != "-" => std::fs::read_to_string(file)
            .map_err(|e| Fault::Failed(format!("cannot read {file}: {e}")))?,
        _ => {
            let mut text = String::new();
            std::io::stdin()
                .read_to_string(&mut text)
                .map_err(|e| Fault::Failed(format!("cannot read standard input: {e}")))?;
            text
        }
    };
    if text.trim().is_empty() {
        return Err(Fault::Wrong("the text is empty".into()));
    }
    Ok(text)
}

/// The project named (by name, folder or id), else the one whose folder this command is run in.
fn project_of<'a>(
    projects: &'a [Value],
    named: Option<&str>,
    here: &Path,
) -> Result<&'a Value, String> {
    let names = || {
        let all: Vec<&str> = projects.iter().map(|p| text(p, "name")).collect();
        format!("the projects are: {}", all.join(", "))
    };
    let holds = |folder: &Path| {
        projects
            .iter()
            .filter(|p| folder.starts_with(text(p, "path")))
            .max_by_key(|p| text(p, "path").len())
    };
    let Some(named) = named else {
        return holds(here).ok_or_else(|| {
            format!(
                "this folder is in no project of Workroom's: say which with --project ({})",
                names()
            )
        });
    };
    let by_name: Vec<&Value> = projects
        .iter()
        .filter(|p| text(p, "name") == named)
        .collect();
    match by_name.as_slice() {
        [one] => return Ok(one),
        [] => {}
        _ => {
            return Err(format!(
                "more than one project is called {named}: name its folder"
            ))
        }
    }
    let number = named.parse::<i64>().ok();
    projects
        .iter()
        .find(|p| number.is_some() && p["id"].as_i64() == number)
        .or_else(|| {
            let folder = std::fs::canonicalize(here.join(named)).ok()?;
            projects
                .iter()
                .find(|p| Path::new(text(p, "path")) == folder)
        })
        .ok_or_else(|| format!("there is no project {named:?}: {}", names()))
}

fn project(client: &Client, given: &Given) -> Result<Value, Fault> {
    let state = client.get("/api/state")?;
    let here = std::env::current_dir()
        .and_then(std::fs::canonicalize)
        .unwrap_or_default();
    let projects = state["projects"].as_array().map_or(&[][..], Vec::as_slice);
    project_of(projects, given.value("--project"), &here)
        .cloned()
        .map_err(Fault::Failed)
}

/// What a new task is told of its agent: an agent program or account the project offers (`kind`), else a named agent
/// of its organization (`agent`), each by its id or its name.
fn agent_of(
    project: &Value,
    named: &[Value],
    want: &str,
) -> Result<(&'static str, String), String> {
    let kinds = project["kinds"].as_array().map_or(&[][..], Vec::as_slice);
    let is =
        |v: &Value, id: &str| text(v, id) == want || text(v, "name").eq_ignore_ascii_case(want);
    if let Some(k) = kinds.iter().find(|k| is(k, "word")) {
        return Ok(("kind", text(k, "word").to_string()));
    }
    if let Some(a) = named.iter().find(|a| is(a, "id")) {
        return Ok(("agent", text(a, "id").to_string()));
    }
    let offered: Vec<&str> = kinds
        .iter()
        .map(|k| text(k, "word"))
        .chain(named.iter().map(|a| text(a, "id")))
        .collect();
    Err(format!(
        "this project has no agent {want:?}: it can run {}",
        offered.join(", ")
    ))
}

/// The workflow of the project's organization that is meant, by its id or its name.
fn workflow_of(listed: &[Value], want: &str) -> Result<String, String> {
    let same = |w: &&Value| text(w, "name").eq_ignore_ascii_case(want);
    let by_id = listed.iter().find(|w| text(w, "id") == want);
    let mut by_name = listed.iter().filter(same);
    match (by_id, by_name.next(), by_name.next()) {
        (Some(w), _, _) | (None, Some(w), None) => Ok(text(w, "id").to_string()),
        (None, Some(_), Some(_)) => Err(format!(
            "more than one workflow is called {want:?}: name its id"
        )),
        (None, None, _) => Err(format!(
            "this project has no workflow {want:?}: it can follow {}",
            listed
                .iter()
                .map(|w| text(w, "id"))
                .collect::<Vec<_>>()
                .join(", ")
        )),
    }
}

/// The first line of the text that says something, as the page titles a task that was given none.
fn title_of(text: &str) -> String {
    let line = text.lines().map(str::trim).find(|l| !l.is_empty());
    let line = line.unwrap_or("").trim_start_matches('#').trim();
    if line.chars().count() <= 80 {
        return if line.is_empty() { "Task" } else { line }.to_string();
    }
    let cut: String = line.chars().take(79).collect();
    format!("{}…", cut.trim_end())
}

/// The tasks of `--after`: their numbers, with commas between.
fn after_of(words: &str) -> Result<Vec<i64>, String> {
    words
        .split(',')
        .map(|n| n.trim().parse::<i64>())
        .collect::<Result<_, _>>()
        .map_err(|_| "--after takes task numbers, with commas between: --after 12,13".into())
}

/// Send the caller's words. When they look like they hold a key, Workroom refuses unless `--anyway` says to go on.
fn post_words(
    client: &Client,
    given: &Given,
    path: &str,
    mut body: Value,
) -> Result<Value, Refused> {
    if given.on("--anyway") {
        body["key_anyway"] = json!(true);
    }
    client.post(path, &body)
}

fn start(client: &Client, given: &Given) -> Done {
    given.at_most(1).map_err(Fault::Wrong)?;
    if let Some(idea) = given.value("--idea") {
        return start_idea(client, given, idea);
    }
    let after = given
        .value("--after")
        .map(after_of)
        .transpose()
        .map_err(Fault::Wrong)?;
    let prompt = text_of(given, given.words.first())?;
    let project = project(client, given)?;
    let mut body = json!({"project_id": project["id"], "prompt": prompt,
        "title": given.value("--title").map_or_else(|| title_of(&prompt), str::to_string),
        "model": given.value("--model").unwrap_or("")});
    if let Some(after) = &after {
        body["after"] = json!(after);
    }
    if let Some(want) = given.value("--agent") {
        let named = client.get(&format!("/api/projects/{}/agents", project["id"]))?;
        let named = named["agents"].as_array().map_or(&[][..], Vec::as_slice);
        let (key, word) = agent_of(&project, named, want).map_err(Fault::Failed)?;
        body[key] = json!(word);
    }
    if let Some(want) = given.value("--workflow") {
        let org = text(&project, "org");
        let listed = client.get(&format!("/api/orgs/{org}/workflows"))?;
        let listed = listed["workflows"]
            .as_array()
            .map_or(&[][..], Vec::as_slice);
        body["workflow"] = json!(workflow_of(listed, want).map_err(Fault::Failed)?);
    }
    let id = post_words(client, given, "/api/tasks", body)?["id"]
        .as_i64()
        .unwrap_or(0);
    // On a workflow whose first step starts its agent by itself, a start here would only meet that one; and one that
    // is to start after others starts by itself.
    let mut did = format!("Made task {id}.\n");
    if after.is_none() {
        let begun = client
            .get(&format!("/api/tasks/{id}"))
            .map_err(|e| Refused::NoAnswer(e.why()))
            .and_then(|view| match view["workflow"]["step"]["starts"] == true {
                true => Ok(view),
                false => client.post(&format!("/api/tasks/{id}/start"), &json!({})),
            });
        match begun {
            Ok(_) => {}
            // Only Workroom's own refusal of the start says that it did not start.
            Err(Refused::Said(why)) => {
                let why = format!("task {id} was made but not started: {why}");
                return Err(Fault::Failed(why));
            }
            // It is made, and its agent may have started: called again, this would make a second one.
            Err(e) => {
                let why = format!("whether its agent started is not known: {}", e.why());
                let made = json!({"id": id, "agent_started": null, "not_read": why});
                print(given, &made, || said::start_not_known(id, &why));
                return Ok(0);
            }
        }
        did = format!("Started task {id}.\n");
    }
    print_started(client, given, id, &did)
}

/// `start --idea N`: the person's Start of an idea an agent proposed, with the words given in place of its own.
fn start_idea(client: &Client, given: &Given, idea: &str) -> Done {
    let idea: i64 = idea.trim_start_matches('#').parse().map_err(|_| {
        Fault::Wrong("--idea takes the number of an idea: see workroom task ideas".into())
    })?;
    // What the agent chose goes with the idea; another choice would be left out without a word.
    for option in ["--agent", "--model", "--workflow", "--after"] {
        if given.value(option).is_some() {
            return Err(Fault::Wrong(format!("{option} does not go with --idea")));
        }
    }
    let mut body = json!({"driver": driver(given.value("--as")).map_err(Fault::Wrong)?.kept()});
    if !given.words.is_empty() || given.value("--file").is_some() {
        let prompt = text_of(given, given.words.first())?;
        body["title"] = json!(title_of(&prompt));
        body["prompt"] = json!(prompt);
    }
    if let Some(title) = given.value("--title") {
        body["title"] = json!(title);
    }
    if given.value("--project").is_some() {
        body["project_id"] = project(client, given)?["id"].clone();
    }
    let made = post_words(
        client,
        given,
        &format!("/api/proposals/{idea}/accept"),
        body,
    )?;
    let id = made["task"].as_i64().unwrap_or(0);
    // True, "after" where it starts by itself after others, or why it did not start.
    match text(&made, "started") {
        "" | "after" => print_started(client, given, id, &format!("Made task {id}.\n")),
        why => Err(Fault::Failed(format!(
            "task {id} was made but not started: {why}"
        ))),
    }
}

fn ideas(client: &Client, given: &Given) -> Done {
    given.at_most(0).map_err(Fault::Wrong)?;
    let state = client.get("/api/state")?;
    let all = |key: &str| state[key].as_array().cloned().unwrap_or_default();
    let (projects, mut ideas) = (all("projects"), all("proposals"));
    if given.value("--project").is_some() {
        let only = project(client, given)?;
        ideas.retain(|p| p["project_id"] == only["id"]);
    }
    for p in &mut ideas {
        let of = projects.iter().find(|o| o["id"] == p["project_id"]);
        p["project"] = json!(of.map_or("(no project)", |o| text(o, "name")));
    }
    print(given, &json!(ideas), || said::ideas(&ideas));
    Ok(0)
}

/// The end of a start: the task as it stands, and how to follow it.
fn print_started(client: &Client, given: &Given, id: i64, did: &str) -> Done {
    print_done(given, id, status(client, id), json!({}), did, |status| {
        let waits = text(&status["line"], "words");
        let (made, waits) = if text(&status["line"], "for") == "after" {
            ("Made", format!("  {}\n", said::plain(waits)))
        } else {
            ("Started", String::new())
        };
        format!(
            "{made} task {id} in {} with {}: {}\n{waits}  Follow it: workroom task wait {id}   or {}\n",
            text(status, "project"),
            said::plain(text(status, "runs_as_name")),
            said::plain(text(status, "title")),
            client.page_of(id)
        )
    })
}

fn list(client: &Client, given: &Given) -> Done {
    given.at_most(0).map_err(Fault::Wrong)?;
    let mut path = format!("/api/tasks?all={}", u8::from(given.on("--all")));
    if given.value("--project").is_some() {
        path.push_str(&format!("&project={}", project(client, given)?["id"]));
    }
    let tasks = client.get(&path)?["tasks"].take();
    print(given, &tasks, || {
        said::list(tasks.as_array().map_or(&[][..], Vec::as_slice))
    });
    Ok(0)
}

fn status(client: &Client, id: i64) -> Result<Value, Refused> {
    client
        .get(&format!("/api/tasks/{id}/status"))
        .map(|s| paged(client, s))
}

/// The status with where the page shows the task: only this side knows the address it asked. For one of several attempts
/// whose choice is open, that is the page of the work, with all of them and the choice.
fn paged(client: &Client, mut status: Value) -> Value {
    status["page"] = json!(match status["try"]["page"].as_str() {
        Some(work) => client.page_at(work),
        None => client.page_of(status["id"].as_i64().unwrap_or(0)),
    });
    status
}

/// The task's number, from a command that takes nothing else.
fn only_task(given: &Given) -> Result<i64, Fault> {
    given.at_most(1).map_err(Fault::Wrong)?;
    given.task().map_err(Fault::Wrong)
}

fn show(client: &Client, given: &Given) -> Done {
    let id = only_task(given)?;
    let mut status = keep::with_versions(client, with_flow(client, status(client, id)?));
    // A Workroom of another version may not say it: the task is shown all the same.
    let restart = client.get("/api/restart").unwrap_or_default();
    status["restart"] = said::of_restart(&restart, id);
    status["clashes"] = client
        .get(&format!("/api/tasks/{id}/clashes"))
        .unwrap_or_default();
    print(given, &status, || {
        // The commit that Finish compares with: the branch as it is now, also after a commit made by hand.
        let diff = client
            .get(&format!("/api/tasks/{id}/diff"))
            .unwrap_or_default();
        let has = |key: &str| diff[key].as_array().is_some_and(|all| !all.is_empty());
        let mut shown = status.clone();
        if has("files") || has("also") {
            shown["commit"] = diff["head"].clone();
        }
        said::show(&shown, text(&status, "page"))
    });
    Ok(0)
}

fn times(client: &Client, given: &Given) -> Done {
    let id = only_task(given)?;
    let times = client.get(&format!("/api/tasks/{id}/times"))?;
    print(given, &times, || said::times(&times));
    Ok(0)
}

/// The end of a wait whose time ran out during an update: nothing is known of the task, so nothing is said of it.
fn time_is_up(why: &str) -> Fault {
    Fault::TimeIsUp(format!(
        "the time is up, and where the task stands could not be read: {why}"
    ))
}

fn wait(client: &Client, given: &Given) -> Done {
    let id = only_task(given)?;
    let until = match given.value("--timeout").map(str::parse::<u64>) {
        None => None,
        Some(Ok(secs)) => Instant::now().checked_add(Duration::from_secs(secs)),
        Some(Err(_)) => return Err(Fault::Wrong("--timeout needs a number of seconds".into())),
    };
    // The first request is not held: it says at once that no Workroom runs here. After it, one that does not answer
    // is one that went away, also in the middle of a held request.
    let mut ever = false;
    let mut lost: Option<Instant> = None;
    // What Workroom said while it is brought up to date, until the task can be read again.
    let mut updating: Option<String> = None;
    let status = loop {
        let left = until.map(|u| u.saturating_duration_since(Instant::now()));
        // Rounded up: the last part of a second is waited for too, not asked for over and over.
        let held = left
            .filter(|_| ever)
            .map_or(if ever { HELD } else { 0 }, |l| {
                l.as_millis().div_ceil(1000) as u64
            })
            .min(HELD);
        match client.get(&format!("/api/tasks/{id}/status?wait={held}")) {
            Ok(status) => {
                (ever, lost, updating) = (true, None, None);
                let up = until.is_some_and(|u| Instant::now() >= u);
                if up || said::wait_code(&status) != said::TIME_IS_UP {
                    break keep::with_versions(client, with_flow(client, paged(client, status)));
                }
            }
            // It is there and at work, however long that takes.
            Err(Refused::Updating(why)) => {
                (ever, lost) = (true, None);
                if until.is_some_and(|u| Instant::now() >= u) {
                    return Err(time_is_up(&why));
                }
                updating = Some(why);
                std::thread::sleep(Duration::from_secs(1));
            }
            // Workroom starts again (an update, a saved setting): the task goes on after it, and so does the wait.
            Err(Refused::NoAnswer(why)) => {
                let up = until.is_some_and(|u| Instant::now() >= u);
                let since = *lost.get_or_insert_with(Instant::now);
                if let (true, Some(why)) = (up, &updating) {
                    return Err(time_is_up(why));
                }
                if !ever || up || since.elapsed() > COMES_BACK {
                    return Err(Fault::Failed(why));
                }
                std::thread::sleep(Duration::from_secs(1));
            }
            Err(said) => return Err(said.into()),
        }
    };
    print(given, &status, || {
        let page = text(&status, "page");
        said::line(&status) + &said::waiting(&status, page) + &keep::waiting(&status)
    });
    Ok(said::wait_code(&status))
}

fn send(client: &Client, given: &Given) -> Done {
    given.at_most(2).map_err(Fault::Wrong)?;
    let id = given.task().map_err(Fault::Wrong)?;
    let words = text_of(given, given.words.get(1))?;
    let sent = post_words(
        client,
        given,
        &format!("/api/tasks/{id}/prompt"),
        json!({ "text": words }),
    )?;
    // It waits in the line only when it is still there: a turn that had just ended may have taken it at once.
    let waits = sent["queued"]
        .as_array()
        .is_some_and(|q| q.iter().any(|m| m["id"] == sent["queued_now"]));
    // Some agent programs take a message in while they work, others only between turns.
    let did = if waits && sent["task"]["state"] == "working" {
        format!("Task {id} has your message: its agent reads it in this turn, or when the turn is over. If the turn fails or is stopped, or the project is paused, it waits with the task until a turn takes it.\n")
    } else if waits {
        format!("Task {id} has your message. It waits until the agent can start on it.\n")
    } else {
        format!("Sent to task {id}.\n")
    };
    print_done(given, id, status(client, id), json!({}), &did, |_| {
        did.clone()
    })
}

/// Which request is answered, as the task's status tells it, and the body of the answer.
fn answer_for<'a>(status: &'a Value, given: &Given) -> Result<(&'a Value, Value), Fault> {
    let failed = |why: String| Err(Fault::Failed(why));
    let id = &status["id"];
    let asked: Vec<&Value> = status["waiting"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|w| w["request"].is_i64())
        .collect();
    let one = match (given.value("--request"), asked.as_slice()) {
        // Every request in `asked` has a number, so a word that is none finds nothing.
        (Some(n), all) => match all.iter().find(|w| w["request"].as_i64() == n.parse().ok()) {
            Some(w) => *w,
            None => return failed(format!("task {id} waits for no answer to a request {n}")),
        },
        (None, [one]) => *one,
        (None, []) if status["waiting"].as_array().is_some_and(|w| !w.is_empty()) => {
            return failed(format!(
                "what task {id} waits for is answered on the page: {}",
                text(status, "page")
            ))
        }
        (None, []) => return failed(format!("task {id} asks nothing now")),
        // An answer is never given to a request the caller may not have seen.
        (None, all) => {
            let numbers: Vec<String> = all.iter().map(|w| w["request"].to_string()).collect();
            return failed(format!(
                "task {id} asks {} things at once: say which with --request ({})",
                all.len(),
                numbers.join(", ")
            ));
        }
    };
    let words = given.words.get(1..).unwrap_or(&[]);
    let wrong = |why: &str| Err(Fault::Wrong(why.into()));
    let why = given.value("--message").unwrap_or("");
    let from_file = given.value("--file").is_some() || words.iter().any(|w| w == "-");
    let one_of = words.len() + usize::from(given.value("--file").is_some());
    match (given.on("--allow"), given.on("--deny"), words) {
        (true, true, _) => wrong("--allow or --deny, not both"),
        (allow, deny, _) if from_file && (allow || deny) => {
            wrong("- and --file give the answer to a question: leave --allow and --deny out")
        }
        _ if from_file && one_of > 1 => {
            wrong("an answer in quotes, - for standard input, or --file FILE: only one of them")
        }
        (_, true, []) => Ok((one, json!({"decision": "deny", "message": why}))),
        (_, _, _) if !why.is_empty() => wrong("--message goes with --deny: it says why"),
        (_, true, _) => wrong("--deny takes no answer beside it (--message says why)"),
        (true, _, []) if one["kind"] == "question" => {
            wrong("it asks a question: give the answer itself, in quotes")
        }
        (true, _, []) => Ok((one, json!({"decision": "allow"}))),
        (false, _, []) if !from_file => wrong("say the answer, --allow or --deny"),
        (_, _, _) if one["kind"] != "question" => {
            wrong("it asks for a permission: answer with --allow or --deny")
        }
        (_, _, words) => {
            let questions: Vec<&str> = one["questions"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|q| text(q, "question"))
                .collect();
            if from_file && questions.len() != 1 {
                return Err(Fault::Wrong(format!(
                    "it asks {} questions, and - or --file answers only one: give one answer each, in their order, in quotes",
                    questions.len()
                )));
            }
            // Read last: what is refused reads nothing.
            let read = match from_file {
                true => vec![text_of(given, words.first())?],
                false => Vec::new(),
            };
            let words = if from_file { &read[..] } else { words };
            if questions.len() != words.len() {
                return Err(Fault::Wrong(format!(
                    "it asks {} question(s) and {} answer(s) were given: one each, in their order, in quotes",
                    questions.len(),
                    words.len()
                )));
            }
            let answers: serde_json::Map<String, Value> = questions
                .iter()
                .zip(words)
                .map(|(q, a)| (q.to_string(), json!(a)))
                .collect();
            Ok((one, json!({"decision": "allow", "answers": answers})))
        }
    }
}

fn answer(client: &Client, given: &Given) -> Done {
    let id = given.task().map_err(Fault::Wrong)?;
    let before = status(client, id)?;
    let (one, body) = answer_for(&before, given)?;
    let path = format!("/api/permissions/{}/answer", one["request"]);
    post_words(client, given, &path, body.clone())?;
    let read = status(client, id).map(|s| with_flow(client, s));
    let did = said::answered(id, one, &body);
    print_done(given, id, read, json!({}), &did, |status| {
        // What was asked since the caller looked is not what the caller saw: the answer says what it was given to.
        did.clone() + &said::waiting(status, text(status, "page"))
    })
}

/// The task as the page reads it, without its conversation: the status does not say what its step offers.
fn view(client: &Client, id: i64) -> Result<Value, Refused> {
    client.get(&format!("/api/tasks/{id}?after={}", i64::MAX))
}

/// The status with where the task is in a workflow of the person's own: `null` on the built-in one, or when unknown.
fn with_flow(client: &Client, mut status: Value) -> Value {
    let view = view(client, status["id"].as_i64().unwrap_or(0)).unwrap_or_default();
    let flow = &view["workflow"];
    status["workflow"] = Value::Null;
    if flow["builtin"] == json!(false) {
        for key in ["step", "steps", "offered", "held"] {
            status["workflow"][key] = flow[key].clone();
        }
    }
    status
}

/// The step that is meant, by its id or its name. One the workflow does not have is Workroom's to refuse.
fn step_named(steps: &Value, want: &str) -> Result<String, String> {
    let all = steps.as_array().into_iter().flatten();
    let named = |s: &&Value| text(s, "name").eq_ignore_ascii_case(want);
    let by_name: Vec<&Value> = all.clone().filter(named).collect();
    match by_name[..] {
        _ if all.clone().any(|s| s["id"] == want) => Ok(want.into()),
        [] => Ok(want.into()),
        [one] => Ok(text(one, "id").into()),
        _ => Err(format!("two steps are called {want:?}: name the id")),
    }
}

fn choose(client: &Client, given: &Given) -> Done {
    go_on(client, given, "outcome")
}

fn move_to(client: &Client, given: &Given) -> Done {
    go_on(client, given, "move")
}

/// Why a move to the step the item is in did nothing, and what does something. The built-in workflow runs no step again.
fn already_there(id: i64, step: &str, flow: &Value, words: bool) -> String {
    let mut out = format!("task {id} is in the step {step:?} already, and nothing was done");
    if flow["builtin"] == json!(false) {
        out.push_str(": --again runs it once more");
    }
    if words {
        out.push_str(&format!("; `workroom task send {id}` reaches its agent"));
    }
    out
}

/// The start of why a choice or a step's second run was refused: the item changed its step meanwhile.
fn went_on(id: i64, from: &str, at: &str) -> String {
    format!("task {id} went from the step {from:?} to {at:?} meanwhile, and nothing was done: `workroom task show {id}`")
}

/// Choose an outcome or move an item, and say where it is then and whether an agent started.
fn go_on(client: &Client, given: &Given, what: &str) -> Done {
    let again = given.on("--again");
    // Where the text for the next agent stands, which may be left out.
    let note = if again { 1 } else { 2 };
    given.at_most(note + 1).map_err(Fault::Wrong)?;
    let id = given.task().map_err(Fault::Wrong)?;
    let missing = || Fault::Wrong("say which: a word of the step's, or a step to move to".into());
    let before = view(client, id)?;
    let flow = &before["workflow"];
    let mut body = if again {
        json!({"step": flow["step"]["id"], "again": true})
    } else {
        let want = given.words.get(1).ok_or_else(missing)?.trim();
        // As a script's unset variable gives it.
        if want.is_empty() {
            return Err(Fault::Failed(match what {
                "outcome" => format!("the word is empty, and nothing was done: name an outcome of the task's step, as in `workroom task choose {id} WORD`"),
                _ => format!("the step is empty, and nothing was done: name the step to move to, as in `workroom task move {id} STEP`"),
            }));
        }
        match what {
            "outcome" => json!({ "word": want }),
            _ => json!({"step": step_named(&flow["steps"], want).map_err(Fault::Failed)?}),
        }
    };
    let word = given.words.get(note);
    let words = word.is_some() || given.value("--file").is_some();
    let stays = |step: &str| Fault::Failed(already_there(id, step, flow, words));
    // Refused here: Workroom's own refusal is in the words of its API.
    if !again && what == "move" && body["step"] == flow["step"]["id"] {
        return Err(stays(text(&body, "step")));
    }
    if words {
        body["message"] = json!(text_of(given, word)?);
    }
    let to = text(&body, "step").to_string();
    let done = match post_words(client, given, &format!("/api/tasks/{id}/{what}"), body) {
        Err(Refused::Said(why)) => {
            // The item may have changed its step since it was looked at: that is said first.
            let now = view(client, id).unwrap_or_default();
            let (from, at) = (
                text(&flow["step"], "id"),
                text(&now["workflow"]["step"], "id"),
            );
            // The built-in workflow offers no outcome and runs no step again.
            let builtin = flow["builtin"] != json!(false);
            return Err(match what {
                _ if at.is_empty() || at == from => Fault::Failed(why),
                "outcome" if builtin => Fault::Failed(why),
                _ if again && builtin => Fault::Failed(went_on(id, from, at) + " shows it"),
                "outcome" => Fault::Failed(
                    went_on(id, from, at)
                        + &format!(" says what can be chosen now. Workroom's reason: {why}"),
                ),
                _ if again => Fault::Failed(
                    went_on(id, from, at)
                        + &format!(
                            " shows it, and --again, typed once more, is for the step {at:?}"
                        ),
                ),
                _ if at == to => stays(at),
                _ => Fault::Failed(why),
            });
        }
        done => done?,
    };
    // It came into that step since it was looked at.
    if done["same"] == json!(true) {
        return Err(stays(text(&done, "step")));
    }
    let turns = |view: &Value| view["turns"].as_array().map_or(0, Vec::len);
    // Workroom answers before the step's own list has run: look until an agent started, or something else is known.
    let until = Instant::now() + Duration::from_secs(10);
    let looked = loop {
        let now = match view(client, id) {
            Ok(now) => now,
            Err(e) => break Err(e),
        };
        let flow = &now["workflow"];
        let runs = text(&flow["running"], "action");
        let started = turns(&now) > turns(&before);
        let busy = flow["busy"] == json!(true);
        let comes = busy && matches!(runs, "" | "start_agent");
        if started || !comes || now["task"]["line"].is_object() || Instant::now() >= until {
            // While the step still runs, that no agent started is not known: `null`.
            break Ok((started || !busy).then_some(started));
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let started = *looked.as_ref().unwrap_or(&None);
    let read = looked
        .and_then(|_| status(client, id))
        .map(|s| with_flow(client, s));
    let moved = json!({"moved": {"step": done["step"], "agent_started": started}});
    let did = said::put(id, flow, text(&done, "step")) + ".\n";
    print_done(given, id, read, moved, &did, said::moved)
}

/// Ask for an update or a finish, which may first wait for room to run a command of the project's: what it waits for is
/// said on standard error, again when its place in the line changes. Not with `--json`, where only a refusal goes there.
fn post_in_line(
    client: &Client,
    given: &Given,
    id: i64,
    what: &str,
    body: &Value,
) -> Result<Value, Refused> {
    let mut told = String::new();
    client.post_in_line(&format!("/api/tasks/{id}/{what}"), body, || {
        let status = status(client, id).unwrap_or_default();
        let waits = &status["command_waits"];
        let words = text(waits, "words");
        if !words.is_empty() && words != told && !given.on("--json") {
            eprintln!("{words} ({}). It starts by itself.", text(waits, "why"));
            told = words.to_string();
        }
        !words.is_empty()
    })
}

fn update(client: &Client, given: &Given) -> Done {
    let id = only_task(given)?;
    let said = post_in_line(client, given, id, "update", &json!({}))?;
    // What came of it is a note in the task's conversation: brought in, nothing newer, or the agent combines it.
    let note = said["events"]
        .as_array()
        .into_iter()
        .flatten()
        .rev()
        .find(|e| e["kind"] == "note" && e["data"]["text"].is_string())
        .map(|e| said::plain(text(&e["data"], "text")));
    let did = note.unwrap_or_else(|| format!("Asked for the update of task {id}.")) + "\n";
    print_done(given, id, status(client, id), json!({}), &did, |status| {
        did.clone() + &said::line(status)
    })
}

/// Ask for the project's check on the task's work as it is, or stop the one that runs. Its end is not waited for.
fn check(client: &Client, given: &Given) -> Done {
    let id = only_task(given)?;
    let said = if given.on("--stop") {
        client.post(&format!("/api/tasks/{id}/check/stop"), &json!({}))?;
        "Asked the check that runs to stop. A check that was stopped has not passed."
    } else {
        // One that waits for room on the machine counts as running too.
        let runs = status(client, id)?["check"]["state"] == "running";
        client.post(&format!("/api/tasks/{id}/check"), &json!({}))?;
        if runs {
            "A check of it runs already or waits for room. The one you asked for begins when that one has ended, \
             unless the work has gone in by then: what the one that runs now finds still counts."
        } else {
            "Asked for the project's check of its last commit. Only what the check then finds counts."
        }
    };
    let did = format!("{said}\n");
    print_done(given, id, status(client, id), json!({}), &did, |status| {
        format!(
            "{did}{}  See how it ends: workroom task wait {id}\n",
            said::line(status)
        )
    })
}

/// Whether Workroom takes a Finish of the task as it stands: of any work at rest (`ready_to_finish` in engine/tasks.rs),
/// but of no quick chat, no attempt other than the one that was kept, and nothing that is online already.
/// Nor of one that works while it rests, unless it is `ready`: its workflow may be at it, which the status does not tell.
/// Nor before the choice that its update waits for.
fn takes_finish(status: &Value, ready: bool) -> bool {
    let (attempt, place) = (&status["attempt"], &status["finish_line"]);
    text(status, "state") == "idle"
        && status["choice_waits"] != true
        && !["answered", "online", "online_back"].contains(&text(status, "standing"))
        && (ready || text(status, "standing") != "working")
        && (attempt.is_null() || (attempt["kept"] == status["id"] && attempt["trial"] != true))
        && (text(place, "state") != "online" || place["newer"] == true)
}

/// What to do about a task that Finish sent back at once, as its check could not be started or it does not fit.
fn sent_back(status: &Value) -> String {
    match (said::back(status), text(status, "standing")) {
        (Some((_, way)), _) if !way.is_empty() => format!(" Take it on: {way}."),
        (_, "check_failed" | "check_unsure") if takes_finish(status, false) => {
            " --anyway finishes it as it is".into()
        }
        _ => String::new(),
    }
}

/// Why `finish` leaves a task that is not ready as it is, and what the caller can do.
fn not_ready(id: i64, status: &Value) -> String {
    if let Some((why, way)) = said::back(status) {
        let url = said::plain(text(&status["finish_line"], "url"));
        let way = match way.as_str() {
            "" => way,
            way => format!(" Take it on: {way}."),
        };
        return format!(
            "not finished: task {id} is online, and {why}.{way} Its pull request: {url}"
        );
    }
    let anyway = match text(status, "standing") {
        _ if !takes_finish(status, false) => "",
        "check_failed" => "--anyway brings the work in although its check did not pass",
        "check_unsure" => {
            "--anyway brings the work in although its check is not known to have passed"
        }
        _ => "--anyway finishes it as it is",
    };
    let again = match text(status, "standing") {
        "check_failed" | "check_unsure" => format!(
            " If the work is not at fault, `workroom task check {id}` runs the check again, and only what it then finds counts."
        ),
        _ => String::new(),
    };
    format!(
        "not finished: task {id} is not ready ({}). See `workroom task show {id}`.{again} {anyway}",
        said::stands(status)
    )
    .trim_end()
    .to_string()
}

/// Have GitHub merge a pull request by itself again, as the page's button does; before that, say what it would be told.
fn merge_again(client: &Client, given: &Given, id: i64, now: &Value, online: &Value) -> Done {
    let not_told = |why: &str| {
        Fault::Failed(format!(
            "not finished: GitHub was not told to merge the pull request of task {id}: {why}"
        ))
    };
    let (head, goes) = (text(now, "head"), text(online, "goes"));
    let url = said::plain(text(&now["finish_line"], "url"));
    // Workroom would refuse it: nothing is offered.
    if online["rules"] != true {
        let held = said::plain(text(online, "held"));
        return Err(match (text(online, "why"), held.as_str()) {
            ("", "") => not_told("somebody merges this project's work online now. Merge it there"),
            ("", _) => not_told(&format!("it changes {held}, which a person merges there")),
            (why, _) => not_told(why),
        });
    }
    // The request names no commit and no repository, and takes no words: what the caller names is compared here.
    let named = given.value("--head") == Some(head) && given.value("--online") == Some(goes);
    let words = given.value("--draft").or(given.value("--title")).is_some();
    if !named || words {
        let told = json!({"sent": false, "head": head, "online": online, "words_unused": words});
        print(given, &told, || {
            said::words_unused(words).to_string() + &said::asks_to_merge(id, head, goes, &url)
        });
        return Ok(said::NEEDS_AN_ANSWER);
    }
    // Workroom keeps the request while the project is paused, and tells GitHub nothing until it is resumed.
    let state = client.get("/api/state")?;
    let mut projects = state["projects"].as_array().into_iter().flatten();
    let paused = projects
        .any(|p| p["id"] == now["project_id"] && p["paused_ts"].as_i64().is_some_and(|ts| ts > 0));
    let path = format!("/api/tasks/{id}/finish-line/online-rules");
    client.post(&path, &json!({})).map_err(|r| match r {
        Refused::Said(why) => not_told(&why),
        other => other.into(),
    })?;
    let told = if paused {
        format!("Nothing was told to GitHub yet, as the project is paused. Once you resume it, Workroom has GitHub merge the pull request of task {id} by itself")
    } else {
        format!("GitHub is told to merge the pull request of task {id} by itself")
    };
    let did = format!(
        "{told}, once the repository's rules are met:\n  {url}\n  See how it ends: workroom task wait {id}\n"
    );
    print_done(given, id, status(client, id), json!({}), &did, |_| {
        did.clone()
    })
}

fn finish(client: &Client, given: &Given) -> Done {
    let id = only_task(given)?;
    let says = words_online(given)?;
    let save = given.value("--save-draft");
    if save.is_some() && given.value("--online").is_some() {
        return Err(Fault::Wrong(
            "--save-draft sends nothing: leave --online out".into(),
        ));
    }
    // Read before how the task stands: a check that fails after this is told below, or refuses the Finish.
    let diff = client.get(&format!("/api/tasks/{id}/diff"));
    let now = status(client, id)?;
    // Work that is done and whose check still runs waits for that in the line, as on the page; so does what was sent back
    // once it is finished again.
    // A quick check that runs then gives way to the check that Finish starts.
    let checks = text(&now, "state") == "idle"
        && (now["check"]["state"] == "running"
            || ["running", "waiting"].contains(&text(&now["quick_check"], "state")))
        && now["last_turn"]["state"] == "done";
    let online_back = text(&now, "standing") == "online_back";
    let ready = if online_back {
        said::back(&now).is_some_and(|(why, _)| why.is_empty())
    } else {
        // One that changed no file has nothing to bring in: its Finish closes it.
        checks
            || ["ready", "answer", "ended", "sent_back", "line_to_finish"]
                .contains(&text(&now, "standing"))
    };
    // The page shows these before it asks; here nobody is asked, so they stop it unless the caller says so. Not where
    // Workroom takes no Finish: what is said of that comes first.
    let left = diff.as_ref().map_or("", |diff| text(diff, "left_behind"));
    let taken = takes_finish(&now, ready) || (online_back && ready);
    if !left.is_empty() && taken && !given.on("--anyway") {
        return Err(Fault::Failed(format!(
            "not finished: {left} See `workroom task show {id}`. --anyway finishes the task without them"
        )));
    }
    // It changes nothing for one that is online.
    let anyway = given.on("--anyway") && !online_back;
    if !ready && !anyway {
        return Err(Fault::Failed(not_ready(id, &now)));
    }
    let diff = diff?;
    let head = given.value("--head").unwrap_or(text(&diff, "head"));
    let online = &diff["online"];
    let goes_online = !text(online, "repo").is_empty();
    if let Some(file) = save {
        save_draft(file, &online["says"])?;
        if !goes_online {
            return Err(Fault::Failed(format!(
                "the draft is saved in {file}, and nothing is sent: this Finish has no repository to send it to"
            )));
        }
    }
    if online_back && text(&now["finish_line"], "kind") == "off" {
        return merge_again(client, given, id, &now, online);
    }
    // Nothing goes online before the caller was told what goes, and where: the command that sends it names both.
    // One that saves the draft always ends here.
    let named = given.value("--head").is_some() && given.value("--online").is_some();
    // Nor with words that a pull request which is open already does not take.
    let unused = online["number"].is_i64() && !says.is_null();
    if save.is_some() || (goes_online && !named) || unused {
        print(
            given,
            &json!({"sent": false, "head": head, "online": online, "files": diff["files"], "words_unused": unused}),
            || {
                said::words_unused(unused).to_string()
                    + &said::asks_to_send(id, head, online, &diff, save, anyway)
            },
        );
        return Ok(said::NEEDS_AN_ANSWER);
    }
    let body = json!({"head": head, "checked": diff["checked"], "online": given.value("--online"), "says": says});
    let merged = post_in_line(client, given, id, "merge", &body)?;
    // Its check could not be started: it was sent back at once, and stands in no line.
    if merged["finish_line"]["state"] == "left" {
        return Err(Fault::Failed(format!(
            "not finished: {}. See `workroom task show {id}`.{}",
            text(&merged["finish_line"], "words"),
            status(client, id).map_or(String::new(), |now| {
                let printed = said::printed(&now["finish_line"]);
                let below = if printed.is_empty() { "" } else { "\n" };
                sent_back(&now) + below + printed.trim_end()
            })
        )));
    }
    let by_hand = if diff["uncommitted"].as_i64().unwrap_or(0) > 0 {
        "  Files changed by hand in its work copy were not committed, so they are not in it.\n"
    } else {
        ""
    };
    let commit = json!({"merge_commit": merged["merge_commit"]});
    let did = said::finished(id, &merged) + by_hand;
    print_done(given, id, status(client, id), commit, &did, |status| {
        let mut out = said::line(status) + by_hand;
        if text(status, "standing") == "line_to_finish" {
            // Of one that goes online its place says who merges it there.
            let online = status["finish_line"]["online"] == true;
            let goes = if online { "" } else { "It goes in by itself. " };
            out.push_str(&format!(
                "  {goes}See when it is in: workroom task wait {id}\n"
            ));
        }
        if text(status, "standing") == "online" {
            out.push_str(&format!(
                "  Once it is merged there, it goes in by itself: workroom task wait {id}\n"
            ));
        }
        if text(status, "standing") == "finishing" {
            out.push_str(&format!("  See how that ends: workroom task wait {id}\n"));
        }
        out
    })
}

/// Write the drafted text to `file`, a new one: one that is there may hold the words somebody changed already.
fn save_draft(file: &str, says: &Value) -> Result<(), Fault> {
    let Some(text) = says["text"].as_str() else {
        return Err(Fault::Failed(
            "nothing is saved and nothing is sent: this Finish opens no pull request, so there is no draft".into(),
        ));
    };
    std::fs::File::create_new(file)
        .and_then(|mut f| f.write_all(format!("{text}\n").as_bytes()))
        .map_err(|e| Fault::Failed(format!("the draft could not be saved in {file}: {e}")))
}

/// What the pull request is to say, from the command: the draft it was shown, a title and a text of its own, or nothing.
fn words_online(given: &Given) -> Result<Value, Fault> {
    let (title, file) = (given.value("--title"), given.value("--text-file"));
    match (given.value("--draft"), title, file) {
        (None, None, None) => Ok(Value::Null),
        _ if given.value("--online").is_none() => Err(Fault::Wrong(
            "--draft, --title and --text-file are for work that goes online: name it with --online"
                .into(),
        )),
        (Some(draft), None, None) => Ok(json!({"draft": draft})),
        (None, Some(title), Some(file)) => {
            let text = std::fs::read_to_string(file)
                .map_err(|e| Fault::Failed(format!("{file} could not be read: {e}")))?;
            Ok(json!({"title": title, "text": text}))
        }
        _ => Err(Fault::Wrong(
            "give --draft alone, or --title and --text-file together".into(),
        )),
    }
}

/// End a task that changed nothing: its answer was its work.
fn done(client: &Client, given: &Given) -> Done {
    let id = only_task(given)?;
    client.post(&format!("/api/tasks/{id}/done"), &json!({}))?;
    let did = format!("Closed task {id}.\n");
    print_done(given, id, status(client, id), json!({}), &did, said::line)
}

/// Give the next move on a task to the person: whoever drove it is through with it.
fn hand_over(client: &Client, given: &Given) -> Done {
    let id = only_task(given)?;
    let why = given.value("--why").unwrap_or("");
    post_words(
        client,
        given,
        &format!("/api/tasks/{id}/hand-over"),
        json!({ "why": why }),
    )?;
    let did = format!("Gave task {id} to the person.\n");
    print_done(given, id, status(client, id), json!({}), &did, said::line)
}

#[cfg(test)]
mod tests;
