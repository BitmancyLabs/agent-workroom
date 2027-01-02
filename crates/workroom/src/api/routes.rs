//! The routes of `/api/`, each handed to the engine, the stream of events, and the files of the page by path.

use super::*;
use crate::agent_files::learned::Kind;
use crate::engine::whose_move::Driver;
use crate::page_reads::reading;

fn id_of(text: &str) -> R<i64> {
    text.parse()
        .map_err(|_| no(400, format!("not an id: {text:?}")))
}

/// The body of a change to one setting, the machine's (`POST /api/settings`) or a project's
/// (`POST /api/projects/N/settings`): `{"key": K, "value": "..."}` sets it, `{"key": K, "unset": true}` takes it out
/// of the file (for a project: it then has what every project has).
pub(super) fn setting_change(body: &Value) -> R<(&str, Option<&str>)> {
    let key = body["key"].as_str().unwrap_or("");
    match (&body["value"], body["unset"].as_bool().unwrap_or(false)) {
        (Value::String(v), false) => Ok((key, Some(v.as_str()))),
        (Value::Null, true) => Ok((key, None)),
        _ => Err(no(
            400,
            "send {\"key\": K, \"value\": \"...\"} to set it, or {\"key\": K, \"unset\": true} to take it out of the file",
        )),
    }
}

/// What a request that was carried out answers. A change (a POST) answers `ok: true` beside what its handler gives,
/// whatever the handler: so every change of the API answers one way (docs/architecture.md, "The HTTP API's
/// answers"). An answer that says `ok` itself, as a check of a folder does, keeps it.
pub(super) fn carried_out(method: &str, mut answer: Value) -> Value {
    if method == "POST" {
        if let Some(fields) = answer.as_object_mut() {
            fields.entry("ok").or_insert(Value::Bool(true));
        }
    }
    answer
}

/// Who asks, as `workroom task` says with each request (`engine::whose_move`); the page says nothing.
fn driver_of(req: &Request) -> R<Driver> {
    let said = req.headers.get("workroom-driver");
    Driver::read(&http::percent_decode(said.map_or("", |s| s.trim()))).map_err(|e| no(400, e))
}

/// What a change's body says. One that names a person is refused: who a request is from is not theirs to say.
pub(super) fn body_of(req: &Request) -> R<Value> {
    let body: Value = if req.method == "POST" && !req.body.is_empty() {
        serde_json::from_slice(&req.body)
            .map_err(|_| no(400, "the request body is not valid JSON"))?
    } else {
        json!({})
    };
    if body.get(crate::people::FIELD).is_some() {
        return Err(no(
            400,
            "person_id cannot be sent: Workroom says itself which person a request is from",
        ));
    }
    Ok(body)
}

/// Carries a request out. `gone` says whether the one who sent it has ended the connection, for the request that may
/// take minutes and is of no use then.
pub(super) fn carry_out(engine: &Arc<Engine>, req: &Request, gone: &dyn Fn() -> bool) -> R<Value> {
    let body = body_of(req)?;
    let parts: Vec<&str> = req.path.trim_matches('/').split('/').collect();
    let driver = driver_of(req)?;
    // The open organization, which an answer is about beside this computer's own things (`engine::placing`).
    let org = reading(|| place::check(engine, req, &parts, &body))?;
    // Only now: a request that is refused for its organization leaves no sign on a task of another.
    engine.heard_from(
        &driver,
        match parts.get(1..3) {
            Some(["tasks", id]) => id.parse().ok(),
            _ => None,
        },
    );
    let answer = answer(engine, req, &parts, body, &driver, org.as_deref(), gone)?;
    let answer = engine.with_move(answer);
    match org {
        Some(org) => reading(|| apart::cut(engine, &req.method, &parts, &org, answer)),
        None => Ok(answer),
    }
}

/// What a request is answered. Lists that can be large are asked for one organization (`org`) where they are read; the
/// others are cut to it afterwards ([`apart::cut`]).
fn answer(
    engine: &Arc<Engine>,
    req: &Request,
    parts: &[&str],
    body: Value,
    driver: &Driver,
    org: Option<&str>,
    gone: &dyn Fn() -> bool,
) -> R<Value> {
    // A side question is no task to ask for or act on: it is reached through its task alone. Looked up as a page reads,
    // or an open task would wait here for a change that waits for the database.
    if let [_, "tasks", id, ..] = parts {
        reading(|| engine.no_side_as_task(id))?;
    }
    match (req.method.as_str(), parts) {
        // What a new task that begins before a message of this one's would start with (`engine::from_message`).
        ("GET", ["api", "tasks", id, "from", message]) => {
            reading(|| engine.begin_from_view(id_of(id)?, id_of(message)?))
        }
        // Side questions (`engine::aside`): asked beside a task, which never sees them.
        ("GET", ["api", "tasks", id, "sides"]) => reading(|| engine.sides_view(id_of(id)?)),
        ("POST", ["api", "tasks", id, "sides"]) => engine.ask_aside(id_of(id)?, None, &body),
        ("GET", ["api", "tasks", id, "sides", side]) => {
            reading(|| engine.side_view(id_of(id)?, id_of(side)?))
        }
        ("POST", ["api", "tasks", id, "sides", side, "ask"]) => {
            engine.ask_aside(id_of(id)?, Some(id_of(side)?), &body)
        }
        ("POST", ["api", "tasks", id, "sides", side, "stop"]) => {
            engine.stop_aside(id_of(id)?, id_of(side)?)
        }
        ("POST", ["api", "tasks", id, "sides", side, "discard"]) => {
            engine.discard_aside(id_of(id)?, id_of(side)?)
        }
        // This and a task's own answer are what an open page shows: read without waiting for what is being written.
        ("GET", ["api", "state"]) => reading(|| {
            let mut state = engine.state()?;
            state["page_build"] = json!(page_build());
            state["me"] = engine.person_called()?;
            state["others"] = engine.others_called()?;
            Ok(state)
        }),
        // What the person who asks is called (`engine::me`).
        ("POST", ["api", "me"]) => engine.say_name(&body),
        ("POST", ["api", "me", "later"]) => engine.name_later(),
        ("POST", ["api", "projects"]) => engine.add_project(&body),
        ("POST", ["api", "projects", "check"]) => engine.check_project(&body),
        ("POST", ["api", "projects", "scan"]) => engine.scan_projects(&body),
        ("POST", ["api", "projects", "clone"]) => engine.clone_project(&body),
        ("POST", ["api", "projects", "new-folder"]) => engine.new_folder(&body),
        ("POST", ["api", "folders"]) => engine.list_folders(&body),
        ("POST", ["api", "projects", id, "check-command"]) => {
            engine.set_check_command(id_of(id)?, &body)
        }
        ("POST", ["api", "projects", id, "own-words"]) => engine.ask_own_words(id_of(id)?, &body),
        ("POST", ["api", "projects", id, "own-words", "yes"]) => {
            engine.yes_to_own_words(id_of(id)?, &body)
        }
        ("POST", ["api", "projects", id, "instructions"]) => {
            engine.set_instructions(id_of(id)?, &body)
        }
        ("POST", ["api", "projects", id, "about"]) => engine.describe_project(id_of(id)?, &body),
        ("POST", ["api", "projects", id, "new-tasks"]) => engine.set_new_tasks(id_of(id)?, &body),
        ("POST", ["api", "projects", id, "pause"]) => engine.pause_project(id_of(id)?, &body),
        ("POST", ["api", "projects", id, "archive"]) => engine.archive_project(id_of(id)?, &body),
        ("POST", ["api", "projects", id, "coordinator"]) => {
            engine.set_coordinator(id_of(id)?, &body)
        }
        ("POST", ["api", "projects", id, "after-finish"]) => {
            engine.set_after_finish(id_of(id)?, &body)
        }
        ("POST", ["api", "projects", id, "setup"]) => engine.set_task_setup(id_of(id)?, &body),
        ("POST", ["api", "projects", id, "after-combine"]) => {
            engine.set_after_combine(id_of(id)?, &body)
        }
        ("GET", ["api", "projects", id, "finish-by"]) => engine.finish_by(id_of(id)?),
        ("GET", ["api", "projects", id, "finish-rules"]) => engine.finish_rules(id_of(id)?),
        ("POST", ["api", "projects", id, "finish-by"]) => engine.set_finish_by(id_of(id)?, &body),
        ("POST", ["api", "projects", id, "made-files"]) => engine.set_made_files(id_of(id)?, &body),
        ("POST", ["api", "projects", id, "same-files"]) => engine.set_same_files(id_of(id)?, &body),
        ("GET", ["api", "projects", id, "clashes"]) => engine.clashes_view(id_of(id)?),
        ("POST", ["api", "projects", id, "clashes", "quiet"]) => {
            engine.quiet_clash(id_of(id)?, &body)
        }
        ("GET", ["api", "projects", id, "packages"]) => engine.project_packages(id_of(id)?),
        ("POST", ["api", "projects", id, "packages"]) => engine.download_packages(id_of(id)?),
        // Move the project's base forward to the remote branch it follows (a fast-forward only), and the task named.
        ("POST", ["api", "projects", id, "update-base"]) => engine.update_base(id_of(id)?, &body),
        ("POST", ["api", "projects", id, "memory"]) => {
            engine.save_memory_by_person(id_of(id)?, &body)
        }
        ("POST", ["api", "projects", id, "files"]) => engine.add_file_by_person(id_of(id)?, &body),
        ("POST", ["api", "projects", id, "files", "remove"]) => {
            engine.remove_file_by_person(id_of(id)?, &body)
        }
        ("POST", ["api", "projects", id, "memory", "remove"]) => {
            engine.remove_memory_by_person(id_of(id)?, &body)
        }
        ("POST", ["api", "projects", id, "memory", "confirm"]) => {
            engine.confirm_memory_by_person(id_of(id)?, &body)
        }
        ("POST", ["api", "projects", id, "memory", "old"]) => {
            engine.set_memory_days(id_of(id)?, &body)
        }
        ("POST", ["api", "projects", id, "rules", rule, "remove"]) => {
            engine.remove_project_rule(id_of(id)?, id_of(rule)?)
        }
        ("GET", ["api", "projects", id, "together"]) => engine.together_view(id_of(id)?),
        ("POST", ["api", "projects", id, "together"]) => engine.set_together(id_of(id)?, &body),
        ("POST", ["api", "projects", id, "tries"]) => engine.create_try(id_of(id)?, &body),
        ("GET", ["api", "projects", id, "tries", t]) => {
            reading(|| engine.try_view(id_of(id)?, id_of(t)?))
        }
        ("POST", ["api", "projects", id, "tries", t, "start"]) => {
            engine.start_try(id_of(id)?, id_of(t)?)
        }
        ("POST", ["api", "projects", id, "tries", t, "keep"]) => {
            engine.keep_attempt(id_of(id)?, id_of(t)?, &body)
        }
        ("POST", ["api", "projects", id, "tries", t, "none"]) => {
            engine.keep_no_attempt(id_of(id)?, id_of(t)?)
        }
        ("POST", ["api", "projects", id, "tries", t, "show"]) => {
            engine.show_who(id_of(id)?, id_of(t)?)
        }
        ("POST", ["api", "tasks"]) => {
            let made = engine.create_task(&body)?;
            engine.driven_by(made["id"].as_i64().unwrap_or(0), driver);
            Ok(made)
        }
        ("POST", ["api", "tasks", id, "rules", rule, "remove"]) => {
            engine.remove_task_rule(id_of(id)?, id_of(rule)?)
        }
        ("POST", ["api", "proposals", id, "accept"]) => engine.accept_proposal(id_of(id)?, &body),
        ("POST", ["api", "proposals", id, "dismiss"]) => engine.dismiss_proposal(id_of(id)?),
        // A message an agent asked to send to another project: nothing but these two decides it.
        ("POST", ["api", "crossings", id, "allow"]) => engine.allow_crossing(id_of(id)?, &body),
        ("POST", ["api", "crossings", id, "refuse"]) => engine.refuse_crossing(id_of(id)?),
        // Later messages in this direction go unasked: a person at the page says it, on the card, and no `workroom` command.
        ("POST", ["api", "crossings", id, "always"]) => match driver {
            Driver::Person if !req.headers.contains_key("workroom-driver") => {
                engine.always_allow_crossing(id_of(id)?, &body)
            }
            _ => Err(no(
                409,
                "only a person always allows messages to another project, on a message's card",
            )),
        },
        ("GET", ["api", "projects", id, "directions"]) => engine.directions_of(id_of(id)?),
        ("POST", ["api", "projects", id, "directions", one, "stop"]) => {
            engine.stop_direction(id_of(id)?, id_of(one)?)
        }
        // What an agent suggested for an agent's notes or skills: only the person decides, here.
        ("POST", ["api", "suggestions", id, "approve"]) => {
            let done = engine.approve_suggestion(id_of(id)?, &body)?;
            engine.settle_tries();
            Ok(done)
        }
        ("POST", ["api", "suggestions", id, "dismiss"]) => {
            let done = engine.dismiss_suggestion(id_of(id)?)?;
            engine.settle_tries();
            Ok(done)
        }
        ("GET", ["api", "suggestions", id, "trial"]) => engine.tasks_to_try(id_of(id)?),
        // It uses the agent's plan or budget twice: a person at the page starts it, and no `workroom` command.
        ("POST", ["api", "suggestions", id, "trial"]) => match driver {
            Driver::Person if !req.headers.contains_key("workroom-driver") => {
                engine.start_trial(id_of(id)?, &body)
            }
            _ => Err(no(
                409,
                "only a person starts a trial, on the suggestion's card",
            )),
        },
        ("POST", ["api", "shares"]) => engine.add_share(&body),
        ("POST", ["api", "shares", id, "allow"]) => engine.allow_share(id_of(id)?, &body),
        ("POST", ["api", "shares", id, "decline"]) => engine.decline_share(id_of(id)?),
        ("POST", ["api", "shares", id, "remove"]) => engine.remove_share(id_of(id)?),
        ("GET", ["api", "tasks", id, "shares"]) => engine.task_shares(id_of(id)?),
        ("GET", ["api", "projects", id, "left-out"]) => engine.left_out(id_of(id)?),
        ("GET", ["api", "projects", id, "folder-files"]) => engine.folder_files(id_of(id)?),
        // The file's path in the folder is one part, its own `/` written %2F.
        ("GET", ["api", "projects", id, "folder-files", name]) => {
            engine.folder_file(id_of(id)?, &http::percent_decode(name))
        }
        ("GET", ["api", "projects", id, "folder-files", name, "shown"]) => {
            engine.folder_file_shown(id_of(id)?, &http::percent_decode(name))
        }
        // Files a chat's agents made go into a plain folder, and out again (`engine::chat_files`).
        ("POST", ["api", "projects", id, "folder-files"]) => {
            engine.put_in_folder(id_of(id)?, &body)
        }
        ("POST", ["api", "projects", id, "folder-files", "undo"]) => {
            engine.take_out_of_folder(id_of(id)?, &body)
        }
        ("GET", ["api", "projects", id, "shares"]) => engine.project_shares(id_of(id)?),
        // A project's memory (`engine::memory`): the notes its agents keep for later tasks.
        ("GET", ["api", "projects", id, "memory"]) => engine.project_memory(id_of(id)?),
        // A project's files (`engine::project_files`): what the person added and its tasks delivered.
        ("GET", ["api", "projects", id, "files"]) => engine.project_files(id_of(id)?),
        // A file's name may hold spaces, sent as %20.
        ("GET", ["api", "projects", id, "files", name]) => {
            engine.project_file(id_of(id)?, &http::percent_decode(name))
        }
        ("GET", ["api", "projects", id, "files", name, "shown"]) => {
            engine.project_file_shown(id_of(id)?, &http::percent_decode(name))
        }
        ("GET", ["api", "projects", id, "memory", name]) => {
            engine.project_memory_file(id_of(id)?, name)
        }
        ("POST", ["api", "chats"]) => engine.create_chat(&body),
        ("GET", ["api", "tasks", id, "carry"]) => engine.carry_chat(id_of(id)?),
        ("GET", ["api", "tasks", id]) => match req.query.get("after") {
            Some(after) => {
                let after = after
                    .parse()
                    .map_err(|_| no(400, "after is the number of an event"))?;
                let id = id_of(id)?;
                reading(|| engine.task_view_after(id, after))
            }
            None => {
                let id = id_of(id)?;
                reading(|| engine.task_view(id))
            }
        },
        // Words in what was said, in every conversation, and the part of a long one around a place (`engine::find_said`).
        ("GET", ["api", "find"]) => {
            let of = |name: &str| req.query.get(name).map_or("", |v| v.as_str());
            engine.find(org, of("q"), of("page"), of("n").parse().unwrap_or(0))
        }
        ("GET", ["api", "tasks", id, "around"]) => {
            let entry = req.query.get("entry").and_then(|e| e.parse().ok());
            let entry = entry.ok_or_else(|| no(400, "entry is the number of an event"))?;
            let id = id_of(id)?;
            reading(|| engine.task_around(id, entry))
        }
        // Where tasks stand, for a program that follows them (`engine::standing`, docs/task-command.md).
        ("GET", ["api", "tasks"]) => engine.tasks_standing(
            req.query.get("project").map(|p| id_of(p)).transpose()?,
            req.query.get("all").is_some_and(|v| v == "1"),
        ),
        ("GET", ["api", "tasks", id, "status"]) => {
            let wait = match req.query.get("wait") {
                Some(secs) => secs
                    .parse()
                    .map_err(|_| no(400, "wait is a number of seconds"))?,
                None => 0,
            };
            let id = id_of(id)?;
            reading(|| engine.task_status(id, wait))
        }
        // Where its time and money went, only read (`engine::task_times`).
        ("GET", ["api", "tasks", id, "times"]) => engine.task_times(id_of(id)?),
        ("GET", ["api", "tasks", id, "diff"]) => engine.diff_to_finish(id_of(id)?),
        // How many of its files clash with the newest version now, before an update (`engine::clash_count`).
        ("GET", ["api", "tasks", id, "clashes"]) => engine.clash_count(id_of(id)?),
        // One changed file as it was and as it is, for the Changes view's previews.
        ("GET", ["api", "tasks", id, "file"]) => engine.task_file(
            engine.work_there(id_of(id)?, req.query.get("project").map(|q| q.as_str()))?,
            req.query.get("path").map_or("", |q| q.as_str()),
            req.query.get("side").map_or("", |q| q.as_str()),
        ),
        // The same file whole, for the person to save.
        ("GET", ["api", "tasks", id, "file", "whole"]) => engine.task_file_whole(
            engine.work_there(id_of(id)?, req.query.get("project").map(|q| q.as_str()))?,
            req.query.get("path").map_or("", |q| q.as_str()),
            req.query.get("at").map_or("", |q| q.as_str()),
        ),
        // A past task's summary, for the reply box of another task (`engine::referred`).
        ("GET", ["api", "tasks", id, "summary"]) => engine.task_summary_view(id_of(id)?),
        // `"here": true` runs the agent on the task's text where it is, and leaves its workflow aside.
        ("POST", ["api", "tasks", id, "start"]) => {
            let id = id_of(id)?;
            let started = match body["here"] == json!(true) {
                true => engine.start_task_here(id),
                false => engine.start_task(id),
            };
            // Of an attempt whose doer is hidden, the refusal does not name it.
            started.map_err(|mut e| {
                e.text = engine.said_of(id, &e.text);
                e
            })
        }
        ("POST", ["api", "tasks", id, "prompt"]) => {
            let sent = engine.prompt_from_person(id_of(id)?, &body)?;
            engine.driven_by(id_of(id)?, driver);
            Ok(sent)
        }
        ("POST", ["api", "tasks", id, "hand-over"]) => {
            engine.hand_over(id_of(id)?, driver, body["why"].as_str().unwrap_or(""))
        }
        ("POST", ["api", "tasks", id, "done"]) => engine.end_unchanged(id_of(id)?, driver),
        ("POST", ["api", "tasks", id, "config"]) => engine.set_config(id_of(id)?, &body),
        ("POST", ["api", "tasks", id, "runs-as"]) => engine.set_runs_as(id_of(id)?, &body),
        ("GET", ["api", "tasks", id, "levels"]) => engine.task_levels(id_of(id)?),
        ("GET", ["api", "tasks", id, "files"]) => {
            engine.task_files(id_of(id)?, req.query.get("q").map_or("", |q| q.as_str()))
        }
        ("POST", ["api", "tasks", id, "queued", q, "now"]) => {
            engine.queued_now(id_of(id)?, id_of(q)?)
        }
        ("POST", ["api", "tasks", id, "queued", q, "move"]) => {
            engine.queued_move(id_of(id)?, id_of(q)?, &body)
        }
        ("POST", ["api", "tasks", id, "queued", q, "edit"]) => {
            engine.queued_edit(id_of(id)?, id_of(q)?, &body)
        }
        ("POST", ["api", "tasks", id, "queued", q, "drop"]) => {
            engine.queued_drop(id_of(id)?, id_of(q)?)
        }
        // A task that waits in line for room (`engine::turn_line`), and the person's three acts on it.
        ("POST", ["api", "tasks", id, "line", "first"]) => engine.line_first(id_of(id)?),
        ("POST", ["api", "tasks", id, "line", "now"]) => engine.line_now(id_of(id)?),
        ("POST", ["api", "tasks", id, "line", "out"]) => engine.line_out(id_of(id)?),
        // The line of finished work, which goes into its project one after the other: the person's acts on it.
        ("POST", ["api", "tasks", id, "finish-line", "first"]) => engine.finish_first(id_of(id)?),
        ("POST", ["api", "tasks", id, "finish-line", "online-back"]) => {
            engine.pull_take_back(id_of(id)?)
        }
        ("POST", ["api", "tasks", id, "finish-line", "online-rules"]) => {
            engine.pull_rules_again(id_of(id)?)
        }
        ("POST", ["api", "tasks", id, "finish-line", "out"]) => engine.finish_out(id_of(id)?),
        // What the line waits for, a command after Finish: go on without it, or run one that did not end well again.
        ("POST", ["api", "tasks", id, "finish-line", "go-on"]) => {
            engine.finish_go_on(id_of(id)?, &body)
        }
        ("POST", ["api", "tasks", id, "finish-line", "run-again"]) => {
            engine.finish_run_again(id_of(id)?, &body)
        }
        ("POST", ["api", "tasks", id, "finish-line", "take-back"]) => {
            engine.finish_take_back(id_of(id)?)
        }
        ("POST", ["api", "tasks", id, "stop"]) => engine.stop(id_of(id)?),
        // Messages between agents (`engine::messages`): an item's, and the person's two acts on a held one.
        ("GET", ["api", "tasks", id, "messages"]) => engine.task_messages(id_of(id)?),
        ("POST", ["api", "messages", id, "release"]) => engine.release_message(id_of(id)?),
        ("POST", ["api", "messages", id, "drop"]) => engine.drop_message(id_of(id)?),
        // The bell's notices (`engine::notices`): read, cleared, nothing else.
        ("GET", ["api", "notices"]) => engine.notices_view(org),
        ("GET", ["api", "news"]) => engine.news_view(),
        ("POST", ["api", "notices", what]) => engine.notices_mark(org, &body, what),
        // Team chats (`engine::rooms`): the person and two to six named agents in one conversation.
        ("GET", ["api", "rooms"]) => engine.rooms_view(),
        ("POST", ["api", "rooms"]) => engine.create_room(&body),
        ("GET", ["api", "rooms", id]) => engine.room_view(id_of(id)?),
        // A file of a team chat, shown, or whole for the person to save.
        ("GET", ["api", "rooms", id, "file"]) => engine.room_file(
            id_of(id)?,
            req.query.get("path").map_or("", |q| q.as_str()),
            req.query.get("at").map_or("", |q| q.as_str()),
        ),
        ("GET", ["api", "rooms", id, "file", "whole"]) => engine.room_file_whole(
            id_of(id)?,
            req.query.get("path").map_or("", |q| q.as_str()),
            req.query.get("at").map_or("", |q| q.as_str()),
        ),
        ("POST", ["api", "rooms", id, "say"]) => engine.room_say(id_of(id)?, &body),
        // The project it is about, and a folder one of its agents asked for (`engine::room_project`).
        ("POST", ["api", "rooms", id, "project"]) => engine.room_project(id_of(id)?, &body),
        ("POST", ["api", "rooms", id, "shares", share, "allow"]) => {
            engine.allow_in_room(id_of(id)?, id_of(share)?, &body)
        }
        ("POST", ["api", "rooms", id, "stop"]) => engine.room_stop(id_of(id)?),
        ("POST", ["api", "tasks", id, "merge"]) => {
            let (id, head) = (id_of(id)?, body["head"].as_str());
            // It changed no file: closed at once, and never in the line of finished work.
            if engine.nothing_to_finish(id, head.unwrap_or(""))? {
                engine.end_unchanged(id, driver)?;
                return Ok(json!({"ok": true, "closed": true}));
            }
            engine.finish_shown(id, &body)?;
            let says = engine.pull_words_of(id, &body)?;
            let done = engine.merge(id, head, body.get("choices"), &says)?;
            // Sent back out of the line, it is for whoever finished it.
            if done["in_line"] == true {
                engine.driven_by(id, driver);
            }
            Ok(done)
        }
        // What a title and a text for its pull request would do online (`engine::pull_text`): nothing is kept or sent.
        ("POST", ["api", "tasks", id, "pull-words"]) => engine.pull_words_look(id_of(id)?, &body),
        ("POST", ["api", "tasks", id, "unkeep"]) => engine.unkeep(id_of(id)?),
        ("POST", ["api", "tasks", id, "update"]) => engine.update(id_of(id)?, body["look"] == true),
        // Files with two versions the person chooses from, their choice, and a version that was not kept
        // (`engine::versions`).
        ("GET", ["api", "tasks", id, "versions"]) => engine.versions_view(id_of(id)?),
        ("POST", ["api", "tasks", id, "versions"]) => engine.settle_versions(id_of(id)?, &body),
        ("GET", ["api", "tasks", id, "version"]) => {
            let number = |name: &str| req.query.get(name).and_then(|n| n.parse::<u32>().ok());
            let (Some(note), Some(n)) = (number("note"), number("n")) else {
                return Err(no(400, "say which version: note=EVENT&n=NUMBER"));
            };
            engine.version_file(id_of(id)?, note.into(), n as usize)
        }
        // Delete one of the big parts of a copy that no sandbox takes any more, as its conversation offered it.
        ("POST", ["api", "tasks", id, "clear"]) => engine.clear_big(id_of(id)?, &body),
        // Delete all that a run in the task makes again, where the disk is short of room.
        ("POST", ["api", "tasks", id, "clear-builds"]) => engine.clear_builds(id_of(id)?),
        // Put a build folder that Workroom moved out of the copy back, while it is kept.
        ("POST", ["api", "tasks", id, "put-back"]) => engine.put_back(id_of(id)?, &body),
        // Run the project's command for after Finish again, on the merge of the task's last Finish.
        ("POST", ["api", "tasks", id, "after-finish"]) => {
            engine.after_finish_again(id_of(id)?, &body)
        }
        // Push branch and Open draft PR (`engine::publish`): what would run, then what the person read and pressed.
        ("GET", ["api", "tasks", id, "publish"]) => engine.publish_view(id_of(id)?),
        ("POST", ["api", "tasks", id, "publish"]) => engine.publish(id_of(id)?, &body),
        ("POST", ["api", "tasks", id, "discard"]) => engine.discard(id_of(id)?),
        ("POST", ["api", "tasks", id, "archive"]) => engine.archive(id_of(id)?, &body),
        // Put aside until later what the task waits for (`engine::later`).
        ("POST", ["api", "tasks", id, "later"]) => engine.put_later(id_of(id)?, &body),
        ("POST", ["api", "tasks", id, "check"]) => engine.run_check(id_of(id)?),
        ("POST", ["api", "tasks", id, "check", "stop"]) => engine.stop_check(id_of(id)?),
        ("POST", ["api", "tasks", id, "check-fix"]) => engine.send_check_to_agent(id_of(id)?),
        ("POST", ["api", "permissions", id, "answer"]) => engine.answer(id_of(id)?, &body),
        ("GET", ["api", "record"]) => {
            let task = req.query.get("task").and_then(|t| t.parse().ok());
            let limit = req
                .query
                .get("limit")
                .and_then(|t| t.parse().ok())
                .unwrap_or(500);
            let actions = req.query.get("actions").map(String::as_str);
            match (org, task) {
                (Some(org), Some(task)) => engine.task_entries_in(org, task, actions, limit),
                (Some(org), None) => engine.record_entries_in(org, actions, limit),
                _ => engine.record_entries(task, actions, limit),
            }
        }
        ("GET", ["api", "record", "actions"]) => Ok(crate::record_actions::json()),
        ("GET", ["api", "record", "verify"]) => {
            engine.verify_and_waiting(req.query.get("fresh").is_some_and(|v| v == "1"))
        }
        // Who still asks without saying an organization, and what is asked of another one (`place.rs`).
        ("GET", ["api", "places"]) => Ok(place::counts().view()),
        ("GET", ["api", "consent"]) => engine.consent_view(),
        ("POST", ["api", "consent"]) => engine.accept_consent(body["hash"].as_str().unwrap_or("")),
        ("GET", ["api", "settings"]) => engine.settings_view(),
        // Start Workroom again once running work has ended (`restart.rs`), what waits for that, and call it off.
        ("GET", ["api", "restart"]) => Ok(engine.restart_view()),
        ("POST", ["api", "restart"]) => restart::ask(engine, &body),
        ("POST", ["api", "restart", "cancel"]) => engine.restart_call_off(),
        ("GET", ["api", "doctor"]) => engine.doctor_view(org),
        ("GET", ["api", "agent-programs"]) => {
            let fresh = req.query.get("fresh").is_some_and(|v| v == "1");
            engine.agents_view(fresh, org)
        }
        // Named agents live in an organization, under its path; a project's are those of the organization it is in.
        ("GET", ["api", "projects", id, "agents"]) => engine.named_agents_of_project(id_of(id)?),
        ("GET", ["api", "projects", id, "workflows"]) => {
            engine.workflows_for_project(id_of(id)?, req.query.get("to").map(String::as_str))
        }
        ("GET", ["api", "projects", id, "may-move"]) => {
            let said = |key: &str| req.query.get(key).map(String::as_str);
            engine.may_move_now(id_of(id)?, said("to"), said("workspace"), said("workflow"))
        }
        ("GET", ["api", "orgs"]) => engine.orgs_view(),
        ("POST", ["api", "orgs"]) => engine.add_org_from(&body),
        ("POST", ["api", "orgs", org]) => engine.change_org(org, &body),
        ("POST", ["api", "orgs", org, "remove"]) => engine.remove_org(org),
        ("POST", ["api", "orgs", org, "initiative"]) => engine.set_initiative(org, &body),
        // The files are read first and the pauses after: an answer that waited in between for what is being written would
        // show the files as they were.
        ("GET", ["api", "orgs", org, "agents"]) => reading(|| engine.named_agents_shown(org)),
        // Nothing starts as a paused agent. `life` names one that is not there any more, where another has its id now.
        ("GET", ["api", "orgs", org, "agents", id, "pause"]) => {
            let life = req.query.get("life").and_then(|l| l.parse().ok());
            reading(|| engine.agent_pause_view(org, id, life))
        }
        ("POST", ["api", "orgs", org, "agents", id, "pause"]) => engine.pause_agent(org, id, &body),
        ("POST", ["api", "orgs", org, "agents", id, "resume"]) => {
            engine.resume_agent(org, id, &body)
        }
        ("POST", ["api", "orgs", org, "agents"]) => engine.add_named_agent(org, &body),
        ("POST", ["api", "orgs", org, "agents", id]) => engine.change_named_agent(org, id, &body),
        ("POST", ["api", "orgs", org, "agents", id, "remove"]) => {
            engine.remove_named_agent(org, id)
        }
        // Workspaces: the parts of an organization that its projects stand under (`crate::workspaces`). `GET /api/orgs`
        // lists them; which one a project is in is a key of its settings.
        ("POST", ["api", "orgs", org, "workspaces"]) => engine.add_workspace(org, &body),
        ("POST", ["api", "orgs", org, "workspaces", id]) => {
            engine.change_workspace(org, &http::percent_decode(id), &body)
        }
        ("POST", ["api", "orgs", org, "workspaces", id, "remove"]) => {
            engine.remove_workspace(org, &http::percent_decode(id))
        }
        ("GET", ["api", "orgs", org, "agents", id, "notes"]) => {
            engine.agent_notes_view(org, id, Kind::Note)
        }
        ("POST", ["api", "orgs", org, "agents", id, "notes"]) => {
            engine.add_agent_note(org, id, Kind::Note, &body)
        }
        ("POST", ["api", "orgs", org, "agents", id, "notes", note]) => {
            engine.change_agent_note(org, id, Kind::Note, note, &body)
        }
        ("POST", ["api", "orgs", org, "agents", id, "notes", note, "remove"]) => {
            engine.remove_agent_note(org, id, Kind::Note, note, &body)
        }
        ("GET", ["api", "orgs", org, "agents", id, "skills"]) => {
            engine.agent_notes_view(org, id, Kind::Skill)
        }
        ("POST", ["api", "orgs", org, "agents", id, "skills"]) => {
            engine.add_agent_note(org, id, Kind::Skill, &body)
        }
        ("POST", ["api", "orgs", org, "agents", id, "skills", skill]) => {
            engine.change_agent_note(org, id, Kind::Skill, skill, &body)
        }
        ("POST", ["api", "orgs", org, "agents", id, "skills", skill, "remove"]) => {
            engine.remove_agent_note(org, id, Kind::Skill, skill, &body)
        }
        ("POST", ["api", "orgs", org, "agents", id, "note-changes", change, "undo"]) => {
            engine.undo_agent_note(org, id, id_of(change)?)
        }
        // How agents (and workflows, and their steps) have done: counted from the turns kept (`crate::track`).
        ("GET", ["api", "track-record"]) => {
            let get = |k: &str| req.query.get(k).map(String::as_str);
            engine.track_record(&crate::engine::track::Asked {
                org,
                by: get("by"),
                days: get("days"),
                agent: get("agent"),
                life: get("life"),
                login: get("login"),
                unknown: get("unknown") == Some("1"),
                workflow: get("workflow"),
                step: get("step"),
            })
        }
        // Goals: files of an organization that group work across its projects (`crate::goals`), and a task's goal.
        ("GET", ["api", "goals"]) => engine.all_goals(),
        ("GET", ["api", "orgs", org, "goals"]) => engine.goals_view(org),
        ("POST", ["api", "orgs", org, "goals"]) => engine.add_goal(org, &body),
        ("POST", ["api", "orgs", org, "goals", id]) => engine.change_goal(org, id, &body),
        ("POST", ["api", "orgs", org, "goals", id, "remove"]) => engine.remove_goal(org, id),
        ("POST", ["api", "tasks", id, "goal"]) => engine.set_task_goal(id_of(id)?, &body),
        // Links between tasks in any projects (`engine::links`): blocks, relates, uses.
        ("GET", ["api", "tasks", id, "links"]) => engine.task_links(id_of(id)?),
        ("POST", ["api", "tasks", id, "links"]) => engine.add_link(id_of(id)?, &body, "person"),
        ("POST", ["api", "links", id, "remove"]) => engine.remove_link(id_of(id)?, "person"),
        // Requests between goals (`engine::requests`): work a task asks of another goal, and its answer.
        ("GET", ["api", "requests"]) => engine.requests_view(),
        ("GET", ["api", "tasks", id, "requests"]) => engine.task_requests(id_of(id)?),
        ("POST", ["api", "tasks", id, "requests"]) => {
            engine.make_request(id_of(id)?, &body, "person")
        }
        // Workflows: files of an organization, a person's move of a task, and a project's board. The workflow a
        // project's new tasks get is a key of its settings.
        ("GET", ["api", "orgs", org, "workflows"]) => engine.workflows_view(org),
        // Examples to start a workflow from: the workflow with the named agents and prompt files it names.
        ("GET", ["api", "workflow-examples"]) => engine.workflow_examples(),
        ("POST", ["api", "orgs", org, "workflow-examples", example]) => {
            engine.add_workflow_example(org, example, &body)
        }
        ("POST", ["api", "orgs", org, "workflows"]) => engine.add_workflow(org, &body),
        ("GET", ["api", "orgs", org, "workflows", id]) => engine.workflow_view(org, id),
        // The items under way in it, for its picture on the page.
        ("GET", ["api", "orgs", org, "workflows", id, "items"]) => {
            reading(|| engine.with_one_row_each(engine.workflow_items(org, id)?))
        }
        ("POST", ["api", "orgs", org, "workflows", id]) => engine.change_workflow(org, id, &body),
        // Which workspace it is for, alone: `{"workspace": "ID"}`, empty for the whole organization.
        ("POST", ["api", "orgs", org, "workflows", id, "workspace"]) => {
            engine.set_workflow_workspace(org, id, &body)
        }
        ("POST", ["api", "orgs", org, "workflows", id, "layout"]) => {
            engine.set_workflow_layout(org, id, &body)
        }
        ("POST", ["api", "orgs", org, "workflows", id, "remove"]) => {
            engine.remove_workflow(org, id)
        }
        // Prompt files: what a workflow's steps tell their agents. A path has slashes, so it goes in the query or
        // the body, not in the address's parts.
        ("GET", ["api", "orgs", org, "prompts"]) => match req.query.get("path") {
            Some(path) => engine.prompt_view(org, path),
            None => engine.prompts_view(org),
        },
        ("POST", ["api", "orgs", org, "prompts"]) => engine.write_prompt(org, &body),
        ("POST", ["api", "orgs", org, "prompts", "remove"]) => engine.remove_prompt(org, &body),
        ("POST", ["api", "tasks", id, "move"]) => engine.move_task(id_of(id)?, &body),
        ("POST", ["api", "tasks", id, "outcome"]) => engine.pick_outcome(id_of(id)?, &body),
        ("POST", ["api", "tasks", id, "release"]) => engine.release_task(id_of(id)?),
        ("GET", ["api", "schedules"]) => engine.schedules_view(),
        ("POST", ["api", "schedules", org, workflow, id, "fire"]) => {
            engine.fire_schedule(org, workflow, id)
        }
        ("GET", ["api", "hooks"]) => engine.hooks_view(),
        ("POST", ["api", "hooks"]) => engine.add_hook(&body),
        ("POST", ["api", "hooks", id]) => engine.change_hook(id, &body),
        ("POST", ["api", "hooks", id, "remove"]) => engine.remove_hook(id),
        ("POST", ["api", "hooks", id, "secret"]) => engine.new_hook_key(id),
        ("GET", ["api", "board"]) => {
            let project = req
                .query
                .get("project")
                .ok_or_else(|| no(400, "say which project: /api/board?project=N"))?;
            engine.with_one_row_each(engine.board(
                id_of(project)?,
                req.query.get("workflow").map(String::as_str),
            )?)
        }
        ("GET", ["api", "accounts"]) => engine.accounts_view(Afresh::from_query(
            req.query.get("fresh").map(String::as_str),
        )),
        ("POST", ["api", "accounts"]) => engine.add_account(&body, org),
        ("POST", ["api", "accounts", id]) => engine.change_account(id, &body, org),
        ("POST", ["api", "accounts", id, "remove"]) => engine.remove_account(id, &body, org),
        ("GET", ["api", "accounts", id, "users"]) => engine.account_users_view(id, org),
        ("POST", ["api", "accounts", id, "offer"]) => engine.offer_account(id, &body),
        ("POST", ["api", "accounts", id, "keep"]) => engine.keep_account(id, &body),
        // For the form that adds a model server of the person's own: the ones on this machine, and one short question.
        ("POST", ["api", "model-servers", "find"]) => engine.find_model_servers(&body),
        ("POST", ["api", "model-servers", "try"]) => engine.try_model_server(&body, gone),
        // A program's own sign-in, update or install, run in a terminal of Workroom's own and shown on the page.
        ("POST", ["api", "accounts", id, "run"]) => engine.start_program_run(id, &body),
        ("GET", ["api", "program-runs"]) => engine.program_runs_view(),
        ("GET", ["api", "program-runs", id]) => engine.program_run_view(id_of(id)? as u64),
        ("POST", ["api", "program-runs", id, "input"]) => {
            engine.program_run_input(id_of(id)? as u64, &body)
        }
        ("POST", ["api", "program-runs", id, "stop"]) => engine.program_run_stop(id_of(id)? as u64),
        // Budgets: limits of the person's own in the settings file, and what the meter holds.
        ("GET", ["api", "budgets"]) => engine.budgets_view(org),
        ("POST", ["api", "budgets"]) => engine.add_budget(&body),
        ("POST", ["api", "budgets", id]) => engine.change_budget(id, &body),
        ("POST", ["api", "budgets", id, "remove"]) => engine.remove_budget(id),
        ("POST", ["api", "budgets", id, "allow"]) => engine.allow_budget(id, &body),
        ("GET", ["api", "usage"]) => engine.usage_view(
            req.query.get("by").map(String::as_str),
            req.query.get("since").map(String::as_str),
            req.query.get("tz").map(String::as_str),
            org,
            req.query.get("workspace").map(String::as_str),
        ),
        // Tools: what agents can do with Workroom's own, and the MCP servers of this machine, which a named agent's file names by their ids.
        ("GET", ["api", "abilities"]) => Ok(engine.abilities_view()),
        ("GET", ["api", "mcp"]) => engine.mcp_view(),
        ("POST", ["api", "mcp"]) => engine.add_mcp(&body, org),
        ("POST", ["api", "mcp", id]) => engine.change_mcp(id, &body),
        ("POST", ["api", "mcp", id, "users"]) => engine.set_mcp_users(id, &body, org),
        ("POST", ["api", "mcp", id, "remove"]) => engine.remove_mcp(id, org),
        // The key a service wants: kept outside every sandbox, for the organizations it is given for, and in no answer.
        ("POST", ["api", "mcp", id, "key"]) => engine.set_tool_key(id, &body, org),
        ("POST", ["api", "mcp", id, "key", "remove"]) => engine.remove_tool_key(id),
        // Signing in to a service instead (`engine/services/connect.rs`): begun, how far it is, the address a browser was
        // sent back to, let be, and signing out.
        ("POST", ["api", "mcp", id, "connect"]) => engine.connect_tool(id, &body, org),
        ("GET", ["api", "mcp", id, "connect"]) => engine.connect_stage(id),
        ("POST", ["api", "mcp", id, "connect", "back"]) => engine.connect_back(id, &body),
        ("POST", ["api", "mcp", id, "connect", "stop"]) => engine.connect_stop(id, &body),
        ("POST", ["api", "mcp", id, "disconnect"]) => engine.disconnect_tool(id),
        // A service among them: what it offers, asked now, and the person's choice for one of its tools.
        ("POST", ["api", "mcp", id, "look"]) => engine.look_at_service(id),
        ("POST", ["api", "mcp", id, "choice"]) => engine.choose_service_tool(id, &body),
        // A key account's key: kept outside every sandbox, and in no answer.
        ("POST", ["api", "accounts", id, "key"]) => engine.set_account_key(id, &body),
        ("POST", ["api", "accounts", id, "key", "remove"]) => engine.remove_account_key(id),
        ("POST", ["api", "settings"]) => {
            let (key, value) = setting_change(&body)?;
            apart::search_account_refused(engine, org, key, value)?;
            engine.change_setting(key, value)
        }
        ("GET", ["api", "projects", id, "settings"]) => engine.project_settings_view(id_of(id)?),
        // A project's settings, and the keys of its table that are not settings: `org`, `workflow`, `intake`.
        ("POST", ["api", "projects", id, "settings"]) => {
            let (key, value) = setting_change(&body)?;
            // A move to another organization may say which workflow the project's new tasks get there.
            let done = match &body["workflow"] {
                Value::Null => engine.change_project_setting(id_of(id)?, key, value)?,
                Value::String(workflow) if key == "org" => {
                    engine.set_project_org(id_of(id)?, value.unwrap_or(""), Some(workflow))?
                }
                _ => return Err(no(400, "workflow is an id, and goes with the key org only")),
            };
            if key == "org" {
                engine.settle_tries();
            }
            Ok(done)
        }
        _ => Err(no(
            404,
            format!("no such endpoint: {} {}", req.method, req.path),
        )),
    }
}

/// How long a stream says nothing before a keep-alive is sent.
const KEEP_ALIVE: Duration = Duration::from_secs(15);
/// How long a stream of a signed-in browser waits for an event before its sign-in is asked for again.
const STILL_EVERY: Duration = Duration::from_secs(1);
/// How soon it is asked for again while it cannot be told.
const TELL_AGAIN: Duration = Duration::from_millis(250);

/// Does the sign-in that opened a stream hold?
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Still {
    Holds,
    Ended,
    /// It could not be read just now, which is no end.
    CannotTell,
}

/// Has the sign-in that opened a stream ended (`still` as in [`events`])? While that cannot be told the answer waits, and
/// the stream with it: it stays open and nothing is sent.
fn ended(still: Option<&dyn Fn() -> Still>) -> bool {
    let Some(still) = still else {
        return false;
    };
    loop {
        match still() {
            Still::Holds => return false,
            Still::Ended => return true,
            Still::CannotTell => std::thread::sleep(TELL_AGAIN),
        }
    }
}

/// The live stream: every event after `after`, then each new one as it happens, as server-sent events. `still` says
/// whether the sign-in that opened it holds (None: this user's own browser, which needs none); the stream ends when
/// it does not. It is told as the organization it names has it ([`apart::Feed`]).
pub(super) fn events(
    engine: &Arc<Engine>,
    req: &Request,
    stream: &mut Conn,
    still: Option<&dyn Fn() -> Still>,
) {
    let Ok(open) = place::open_at(req) else {
        return respond_json(stream, 400, &json!({"error": place::TWO}));
    };
    let feed = apart::Feed::new(engine, place::part(engine, open));
    // Subscribe first, then read what is stored: an event that lands in between arrives twice and is dropped
    // by its number; none is missed.
    let live = engine.subscribe();
    let after: i64 = req
        .headers
        .get("last-event-id")
        .or(req.query.get("after"))
        .and_then(|t| t.parse().ok())
        .unwrap_or(0);
    let head = format!(
        "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nCache-Control: no-store\r\nX-Content-Type-Options: nosniff\r\n\
         Content-Security-Policy: {PAGE_RULES}\r\nConnection: close\r\n\r\n"
    );
    if stream.write_all(head.as_bytes()).is_err() {
        return;
    }
    let mut last = after;
    // What is stored comes in batches; every one of them is sent, not the first alone.
    loop {
        if ended(still) {
            return;
        }
        let batch = engine.events_after(last);
        let n = batch.len();
        for e in batch {
            let id = e["id"].as_i64().unwrap_or(0);
            let told = feed.told(e.to_string());
            if told.is_some_and(|text| !put_event(stream, id, &text)) {
                return;
            }
            last = last.max(id);
        }
        if n < crate::engine::EVENT_BATCH {
            break;
        }
    }
    follow(&live, stream, last, still, &|text| feed.told(text))
}

fn put_event(stream: &mut Conn, id: i64, text: &str) -> bool {
    // An event that is not kept (numbered 0: what is under way now, such as a sandbox being made) carries no
    // number, so the browser's place in the stream stays at the last kept one.
    let line = if id == 0 {
        format!("data: {text}\n\n")
    } else {
        format!("id: {id}\ndata: {text}\n\n")
    };
    stream
        .write_all(line.as_bytes())
        .and_then(|_| stream.flush())
        .is_ok()
}

/// The part of [`events`] that waits for new ones, after event `last`. The sign-in is asked for before every event
/// and at least every [`STILL_EVERY`], so none is sent once it ended. `told` says how each is sent, or that it is not.
pub(super) fn follow(
    live: &Receiver<(i64, String)>,
    stream: &mut Conn,
    mut last: i64,
    still: Option<&dyn Fn() -> Still>,
    told: &dyn Fn(String) -> Option<String>,
) {
    let wait = if still.is_some() {
        STILL_EVERY
    } else {
        KEEP_ALIVE
    };
    let mut wrote = Instant::now();
    loop {
        let got = live.recv_timeout(wait);
        if ended(still) {
            return;
        }
        match got {
            Ok((id, text)) => {
                if id != 0 && id <= last {
                    continue;
                }
                if told(text).is_some_and(|text| !put_event(stream, id, &text)) {
                    return;
                }
                last = last.max(id);
                wrote = Instant::now();
            }
            Err(RecvTimeoutError::Timeout) if wrote.elapsed() >= KEEP_ALIVE => {
                if stream
                    .write_all(b": keep-alive\n\n")
                    .and_then(|_| stream.flush())
                    .is_err()
                {
                    return;
                }
                wrote = Instant::now();
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

pub(super) fn asset(path: &str) -> Option<(&'static str, &'static str)> {
    match path {
        "/" | "/index.html" => Some(("text/html; charset=utf-8", INDEX_HTML)),
        "/ui.js" => Some(("text/javascript; charset=utf-8", UI_JS)),
        "/ui-pages.js" => Some(("text/javascript; charset=utf-8", UI_PAGES_JS)),
        "/ui-graph.js" => Some(("text/javascript; charset=utf-8", UI_GRAPH_JS)),
        "/ui.css" => Some(("text/css; charset=utf-8", UI_CSS)),
        "/ui-licences.txt" => Some(("text/plain; charset=utf-8", UI_LICENCES)),
        "/signin.js" => Some(("text/javascript; charset=utf-8", SIGNIN_JS)),
        "/signin.css" => Some(("text/css; charset=utf-8", SIGNIN_CSS)),
        "/starting.js" => Some(("text/javascript; charset=utf-8", STARTING_JS)),
        "/design/theme.css" => Some(("text/css; charset=utf-8", DESIGN_THEME)),
        _ => None,
    }
    .map(|(kind, built)| {
        let name = path.trim_start_matches('/');
        let name = if name.is_empty() { "index.html" } else { name };
        (kind, page_text(name, built))
    })
}
