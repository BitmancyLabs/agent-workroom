//! What `workroom task` prints for a person, from what the API says of a task (`engine/standing.rs`), and the exit code
//! a wait ends with.

use serde_json::Value;

use crate::unseen;
use crate::workflows::RUN_QUICK_CHECK;

/// What a wait, and nothing else, ends with besides 0 and 1.
pub const NEEDS_AN_ANSWER: u8 = 3;
pub const TIME_IS_UP: u8 = 4;

/// Where a task stands, in words; and, of one whose Finish is the person's to press, that a person merges it online.
pub fn standing(status: &Value) -> String {
    // However its last turn ended: no Finish is taken before it, and nothing is lost meanwhile.
    if status["choice_waits"] == true {
        return "its update waits for you to choose which version of a file to keep".into();
    }
    match plain(text(status, "person_merges")).as_str() {
        "" => stands_at(status),
        held => format!(
            "{}; a person merges it online, because it changes {held}",
            stands_at(status)
        ),
    }
}

/// What its next turn waits for is said as the page says it (`engine/waits.rs`).
fn stands_at(status: &Value) -> String {
    // A task in line has its reason there, any other in `waits`.
    let waits = if status["line"].is_null() {
        &status["waits"]
    } else {
        &status["line"]
    };
    let why = plain(text(waits, "why")).replace('\n', " ");
    let why = why.trim_end_matches('.');
    match text(status, "standing") {
        "restarting" | "before_you_start" if !why.is_empty() => return why.to_string(),
        "restarting" => "goes on by itself after a restart of Workroom",
        "before_you_start" => "waiting for you to accept “Before you start” on Workroom's page",
        "starts_later" => {
            return format!("could not start yet, {}", plain(text(waits, "words")));
        }
        "agent_paused" if !why.is_empty() => {
            return format!("waiting for its agent, until you start it again: {why}");
        }
        "agent_paused" => "waiting for its agent, until you start it again",
        "in_line" if text(waits, "for") == "held" => return format!("waiting in line: {why}"),
        "in_line" if text(waits, "for") == "server" => {
            return format!("waiting for its model server: {why}")
        }
        // The place, as the page says it.
        "waits_for_room" if !text(waits, "words").is_empty() => {
            return plain(text(waits, "words")).replacen('W', "w", 1)
        }
        "waits_for_room" => "waiting for room in its workflow",
        "not_started" => "not started",
        "working" if text(status, "step_waits") == RUN_QUICK_CHECK => {
            "waiting in its step for the project's quick check"
        }
        "working" => "working",
        "resting" => "resting until its account's usage limit resets",
        "in_line" => "waiting in line for room to start",
        "waits_for_tasks" => "waiting for other tasks to be finished",
        "waits_for_items" => "waiting for the tasks it made",
        "line_to_finish" => "in line to finish",
        "online" => "online in a pull request, waiting to be merged there",
        "online_back" => "online in a pull request that does not go on without you",
        "sent_back" if status["kept_out"].is_object() => {
            let kept_out = &status["kept_out"];
            let since = match kept_out["mended"] == true {
                true => ". It was mended since",
                false => "",
            };
            let why = plain(text(kept_out, "why"));
            return format!("its Finish did not go in: {why}{since}");
        }
        "sent_back" if text(&status["move"], "who") == "maker" => "finished, but not in",
        "sent_back" => "finished, but not in; it waits for you",
        "asks" => "waiting for your answer",
        "held" => "from outside, waiting for you to let it in",
        "decide" => "waiting for you to decide in its workflow",
        "failed" => "its last turn failed",
        "stopped" => "stopped before it was done",
        "interrupted" => "needs you: cut when Workroom stopped, and does not go on by itself",
        "check_failed" => "its check did not pass",
        "check_unsure" => "its check is not known to have passed: look at it",
        "quick_check_found" => "its quick check found something; its full check has not run",
        "ready" => {
            let ready = if text(&status["move"], "who") == "maker" {
                "its work is ready to finish"
            } else {
                "ready for you to finish"
            };
            // Not a word of a check that passed: only the quick one has looked.
            let quick = plain(text(&status["quick_check"], "words"));
            if !quick.is_empty() {
                return format!("{ready}; {quick}");
            }
            ready
        }
        "answer" => "its answer is ready to read, no file changed",
        "ended" => "at the end of its workflow, with nothing to bring in",
        "answered" => "answered",
        at @ ("finishing" | "finished") => {
            // Work that went in although its check had not passed on it says so.
            let check = match text(&status["went_in_check"], "words") {
                "" => String::new(),
                words => format!(", although its check {words}"),
            };
            return if at == "finished" {
                format!("finished: its work is in the project{check}")
            } else {
                format!(
                    "its work is in the project{check}; the project's command after Finish runs"
                )
            };
        }
        "done" => "closed: there was nothing to bring in",
        "discarded" => "discarded",
        other => other,
    }
    .to_string()
}

/// Why, for a wait whose words above do not say it all: the room a task in line waits for, what refused its start, or
/// when it goes on after a usage limit.
fn why(status: &Value) -> &str {
    match text(status, "standing") {
        "in_line" if !matches!(text(&status["line"], "for"), "held" | "server") => {
            text(&status["line"], "why")
        }
        "waits_for_tasks" | "waits_for_room" => text(&status["line"], "why"),
        "starts_later" | "resting" => text(&status["waits"], "why"),
        _ => "",
    }
}

/// Where a task stands and, when somebody else drives it, who has the next move and when they were last heard of.
///
/// Of a row that stands for all attempts at one piece of work: how all of them stand. Of one attempt: which it is, and
/// what became of the choice.
pub fn stands(status: &Value) -> String {
    let attempt = plain(text(&status["attempt"], "words"));
    if attempt.is_empty() && status["attempts"].is_array() {
        return plain(text(&status["try"], "words"));
    }
    if !attempt.is_empty() {
        // The words that follow a finish or a follow-up are not for it: it is chosen first.
        let at = match text(status, "standing") {
            "ready" | "answer" => "done".to_string(),
            "interrupted" => "cut when Workroom stopped, and does not go on by itself".into(),
            _ => standing(status),
        };
        return format!("{at}. {}", attempt.trim_end_matches('.'));
    }
    let next = &status["move"];
    // The person has put it aside: it stands where it stands, and says so.
    if next["later"].is_object() {
        let until = match next["later"]["until"].as_i64() {
            Some(ts) if ts > 0 => crate::budgets::shown(ts, &jiff::tz::TimeZone::system()),
            _ => "something happens on it".into(),
        };
        return format!("{}, put aside until {until}", standing(status));
    }
    let at = standing(status);
    let words = plain(text(next, "words"));
    if words.is_empty() {
        return at.to_string();
    }
    // A time as the machine's own clock shows it.
    let time = |key: &str| {
        next[key]
            .as_i64()
            .map(|ts| crate::budgets::shown(ts, &jiff::tz::TimeZone::system()))
            .unwrap_or_default()
    };
    let (seen, since) = (time("seen"), time("since"));
    if next["quiet"] == true {
        format!("{at}. {words} {seen}")
    } else if seen.is_empty() {
        format!("{at}. {words}")
    } else if since.is_empty() {
        format!("{at}, {words} (last seen {seen})")
    } else {
        format!("{at}, {words} since {since} (last seen {seen})")
    }
}

/// How a wait that ended on this status ends: 0 when the work is there, [`NEEDS_AN_ANSWER`] when it goes on once a
/// person has answered or decided, 1 when it went wrong.
pub fn wait_code(status: &Value) -> u8 {
    match text(status, "standing") {
        _ if status["choice_waits"] == true => NEEDS_AN_ANSWER,
        // A person looks at what a command could not say of itself.
        "finished" if text(&status["after_finish"], "state") == "unsure" => NEEDS_AN_ANSWER,
        "finished"
            if text(&status["after_finish"], "state") != "done"
                && !status["after_finish"].is_null() =>
        {
            1
        }
        "ready" | "answer" | "ended" | "answered" | "finished" | "done" => 0,
        "asks" | "held" | "decide" | "not_started" | "before_you_start" | "sent_back"
        | "online_back" | "check_unsure" | "agent_paused" => NEEDS_AN_ANSWER,
        "working" | "resting" | "restarting" | "starts_later" | "in_line" | "waits_for_tasks"
        | "waits_for_items" | "waits_for_room" | "line_to_finish" | "finishing" | "online" => {
            TIME_IS_UP
        }
        _ => 1,
    }
}

pub fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}

/// Text of an agent's for a terminal: a character that moves the cursor, hides words or turns their order is written out
/// by name, as on the page. A request to run a command must read as what it is.
pub fn plain(text: &str) -> String {
    unseen::written_out(text)
}

/// What a program printed, for a terminal: without such characters, which programs use to draw with.
fn output(text: &str) -> String {
    unseen::each(text, false)
        .filter_map(|(c, hidden)| (!hidden).then_some(c))
        .collect()
}

fn indented(text: &str, by: &str) -> String {
    each_line(&plain(text), by)
}

/// A command or a path, or what else an agent asks to do, to its last character; and where something in it doesn't show,
/// that it is written out.
fn asked_exactly(text: &str) -> String {
    let out = unseen::written_out_exactly(text);
    let says = if out == text { "" } else { WRITTEN_OUT };
    each_line(&out, "  ") + says
}

/// The page says the same (web-app/src/lib/unseen.ts).
const WRITTEN_OUT: &str = "  (This holds characters that don't show; they are written out here.)\n";

fn each_line(text: &str, by: &str) -> String {
    text.trim_end()
        .lines()
        .map(|l| format!("{by}{l}\n"))
        .collect()
}

/// What git and the person's push check printed where the push of a Finish failed, of its `place`; else nothing.
pub fn printed(place: &Value) -> String {
    each_line(&output(text(place, "printed")), "  | ")
}

/// `Task 5 (Fix the login page): working.`
///
/// One in the line of finished work says its place, or why it left, and what the line stands still for. One whose work is
/// in says what keeps the rest of its finish waiting.
pub fn line(status: &Value) -> String {
    let place = &status["finish_line"];
    let chooses = status["choice_waits"] == true;
    let in_it = !chooses
        && ["line_to_finish", "sent_back", "online", "online_back"]
            .contains(&text(status, "standing"));
    let at = stands(status);
    let (mut stands, mut more) = (at.clone(), String::new());
    if in_it && !text(place, "words").is_empty() {
        stands = plain(text(place, "words")).replace('\n', " ");
        // Online, or on its way there: who merges it.
        let online = place["state"] == "online" || place["online"] == true;
        if place["still"] == true || online && !text(place, "why").is_empty() {
            more = format!("  {}.\n", plain(text(place, "why")));
        }
        if !text(place, "url").is_empty() {
            more.push_str(&format!("  {}\n", plain(text(place, "url"))));
        }
        more = printed(place) + &more;
    } else if text(status, "standing") == "finishing" && !text(place, "why").is_empty() {
        stands = plain(text(place, "words"));
        more = format!("  {}.\n", plain(text(place, "why")));
    }
    if status["kept_out"].is_object() && !chooses {
        let id = &status["id"];
        stands = at;
        more = format!("  Finish it again: workroom task finish {id}\n{more}");
    }
    if let Some((_, way)) = back(status).filter(|(_, way)| !way.is_empty()) {
        more.push_str(&format!("  Take it on: {way}\n"));
    }
    format!(
        "Task {} ({}): {stands}.\n{more}",
        status["id"],
        plain(text(status, "title")).replace('\n', " "),
    )
}

/// Of a task whose pull request does not go on by itself: why `finish` refuses it, empty where that takes it on, and the
/// commands that take it on, empty where none does. Nothing where it is not known what is in its way.
pub fn back(status: &Value) -> Option<(&'static str, String)> {
    if text(status, "standing") != "online_back" || status["choice_waits"] == true {
        return None;
    }
    let id = &status["id"];
    let finish = format!("workroom task finish {id}");
    let update = format!("workroom task update {id}");
    let first = format!("{update}, then {finish}");
    let place = &status["finish_line"];
    // Its pull request is over, it was finished again and left the line here: `kind` is why it left.
    if text(place, "state") == "left" {
        let two = ["clash", "choice", "choose"].contains(&text(place, "kind"));
        return Some(("", if two { first } else { finish }));
    }
    Some(match text(place, "kind") {
        "off" | "closed" | "elsewhere" => ("", finish),
        "check" => (
            "a check failed there: finished again as it is, the same check would stand",
            format!("{update} once newer work is in the project, then {finish}; or run the check again online"),
        ),
        "clash" => ("it clashes with newer work there", first),
        "behind" => ("newer work went in there before it", first),
        "added" => ("somebody added to it there, which is not in the task yet", first),
        "review" => (
            "somebody asked for changes there",
            format!("read online what was asked, then workroom task send {id} TEXT"),
        ),
        "person" => ("a person merges it there, because of a file it changes", String::new()),
        _ => return None,
    })
}

/// Said first where a title or a text was `given` for a pull request that is open already.
pub fn words_unused(given: bool) -> &'static str {
    if given {
        "The pull request is open already, so the title and the text you gave are not used there.\n"
    } else {
        ""
    }
}

/// What `finish` would have GitHub told of a pull request it stopped merging by itself, and the command that does it.
pub fn asks_to_merge(id: i64, head: &str, goes: &str, url: &str) -> String {
    let repo = goes.split(':').next().unwrap_or("");
    format!(
        "Nothing is sent yet. Finishing task {id} has GitHub merge its pull request on {repo} by itself again, once the \
         repository's rules are met:\n  {url}\nDo it with:\n  workroom task finish {id} --head {head} --online {goes}\n"
    )
}

/// `word` as one word of a shell's.
pub fn quoted(word: &str) -> String {
    format!("'{}'", word.replace('\'', "'\\''"))
}

/// What a finish would send online, and the command that sends it: with the draft as it is, or with its text from the
/// file it was `saved` in. `anyway`: the caller gave `--anyway`, which the printed commands then need too.
pub fn asks_to_send(
    id: i64,
    head: &str,
    online: &Value,
    diff: &Value,
    saved: Option<&str>,
    anyway: bool,
) -> String {
    let anyway = if anyway { " --anyway" } else { "" };
    let one_line = |text: &str| plain(text).replace('\n', " ");
    let files = diff["files"].as_array().map_or(0, Vec::len);
    let (repo, base) = (
        one_line(text(online, "repo")),
        one_line(text(online, "base")),
    );
    let held = one_line(text(online, "held"));
    let held = if held.is_empty() {
        held
    } else {
        format!("It changes {held}, which a person merges in this project. ")
    };
    let who = if online["rules"] == true {
        "GitHub merges it there by itself once the repository's rules are met, or at once where it has none"
    } else {
        "Whoever may merge there does that"
    };
    let does = match online["number"].as_i64() {
        Some(n) => format!("adds to pull request #{n} on {repo}"),
        None => format!("opens a pull request on {repo}, into {base}"),
    };
    let says = &online["says"];
    // Shown a line in from the left, so that no line of it reads as one of the command's own.
    let mut words = String::new();
    if says.is_object() {
        let whose = match text(says, "by") {
            "agent" => "Its agent drafted these words",
            "person" => "These are the words you wrote",
            _ => "Nobody wrote any words for it, so it says only this",
        };
        let old = if says["old"] == true {
            "; the work changed since"
        } else {
            ""
        };
        words = format!(
            "{whose}{old}:\n  | {}\n  |\n",
            one_line(text(says, "title"))
        );
        for line in plain(text(says, "text")).lines() {
            words.push_str(format!("  | {line}").trim_end());
            words.push('\n');
        }
        for does in says["does"].as_array().into_iter().flatten() {
            words.push_str(&format!("{}\n", one_line(does.as_str().unwrap_or(""))));
        }
        if says["template"].is_string() {
            words.push_str("The repository has a template for the text, which nobody filled in.\n");
        }
        words.push_str(&match saved {
            Some(file) => format!(
                "The text is saved in {}: change it there, and the title in the command.\n",
                one_line(file)
            ),
            None => format!(
                "Other words: --title T --text-file F in place of --draft. To edit these: workroom task finish {id} --head {head} --save-draft F{anyway}\n"
            ),
        });
    }
    let draft = match (saved, text(says, "draft")) {
        (Some(file), _) => format!(
            " --title {} --text-file {}",
            quoted(&one_line(text(says, "title"))),
            quoted(file)
        ),
        (None, "") => String::new(),
        (None, draft) => format!(" --draft {}", one_line(draft)),
    };
    format!(
        "Nothing is sent yet. Finishing task {id} {does}:\n  {}\n  {files} file{} changed. Look at them first, on the task's page.\n\
         {words}{held}{who}, and then it goes into the project here. Send it with:\n  \
         workroom task finish {id} --head {head} --online {}{draft}{anyway}\n",
        one_line(text(online, "title")),
        if files == 1 { "" } else { "s" },
        one_line(text(online, "goes")),
    )
}

/// The tasks as tables: number, where each stands, project, title. Apart, as the server says whose move each waits
/// for: the person's, somebody else's, and those that wait for nobody.
pub fn list(tasks: &[Value]) -> String {
    if tasks.is_empty() {
        return "No open tasks (--all shows the finished, closed, discarded and archived ones too).\n"
            .into();
    }
    [
        ("you", "Waiting for you"),
        ("maker", "Waiting for someone else"),
        ("", "Waiting for nobody"),
    ]
    .iter()
    .filter_map(|(who, title)| {
        let of: Vec<&Value> = tasks
            .iter()
            .filter(|t| text(&t["move"], "who") == *who)
            .collect();
        (!of.is_empty()).then(|| format!("{title} ({})\n{}", of.len(), table(&of)))
    })
    .collect::<Vec<_>>()
    .join("\n")
}

fn table(tasks: &[&Value]) -> String {
    let rows: Vec<[String; 4]> = tasks
        .iter()
        .map(|t| {
            [
                t["id"].to_string(),
                stands(t),
                plain(text(t, "project")),
                plain(text(t, "title")).replace('\n', " "),
            ]
        })
        .collect();
    let wide = |i: usize| rows.iter().map(|r| r[i].chars().count()).max().unwrap_or(0);
    let (a, b, c) = (wide(0), wide(1), wide(2));
    rows.iter()
        .map(|[id, stands, project, title]| {
            format!("  {id:>a$}  {stands:<b$}  {project:<c$}  {title}\n")
        })
        .collect()
}

/// What waits for an answer, each with the command that answers it.
pub fn waiting(status: &Value, page: &str) -> String {
    let id = &status["id"];
    let list = status["waiting"].as_array().map_or(&[][..], Vec::as_slice);
    let mut out = String::new();
    for w in list {
        // Always with its number: the task may ask something else before the answer is given.
        let which = match w["request"].as_i64() {
            Some(n) => format!(" --request {n}"),
            None => String::new(),
        };
        match text(w, "kind") {
            "question" => {
                let questions = w["questions"].as_array().map_or(&[][..], Vec::as_slice);
                out.push_str("It asks:\n");
                for q in questions {
                    out.push_str(&indented(text(q, "question"), "  "));
                    for o in q["options"].as_array().into_iter().flatten() {
                        out.push_str(&indented(o.as_str().unwrap_or(""), "    - "));
                    }
                }
                out.push_str(&format!(
                    "  Answer: workroom task answer {id}{which}{}\n",
                    " \"...\"".repeat(questions.len().max(1))
                ));
            }
            kind @ ("permission" | "plan") => {
                out.push_str(&if kind == "plan" {
                    "It wants to start work on this plan:\n".to_string()
                } else {
                    format!("It wants to use {}:\n", plain(text(w, "tool")))
                });
                out.push_str(&if kind == "plan" {
                    indented(text(w, "what"), "  ")
                } else {
                    asked_exactly(text(w, "what"))
                });
                out.push_str(&format!(
                    "  Answer: workroom task answer {id}{which} --allow   (or --deny)\n"
                ));
            }
            "folder" => out.push_str(&format!(
                "It asks to read a folder:\n{}{}  Pick and allow it on the page: {page}\n",
                indented(text(w, "what"), "  "),
                indented(text(w, "why"), "  ")
            )),
            _ => out.push_str(&format!(
                "Its workflow waits for you:\n{}{}",
                indented(text(w, "what"), "  "),
                choices(status, page)
            )),
        }
    }
    out
}

/// How a choice in the workflow is made: a command for each outcome the step offers, and moving the item by hand. An item
/// from outside is let in on the page.
fn choices(status: &Value, page: &str) -> String {
    let (id, flow) = (&status["id"], &status["workflow"]);
    if flow.is_null() || flow["held"] == true {
        return format!("  Decide on the page: {page}\n");
    }
    let mut out = String::new();
    for o in flow["offered"].as_array().into_iter().flatten() {
        let (word, to) = (text(o, "word"), step_name(flow, text(o, "to")));
        out.push_str(&format!(
            "  Choose: workroom task choose {id} {word}   (goes on to {to})\n"
        ));
    }
    // Refused while a turn runs, as one that combines newer work may, and before "Before you start" is accepted.
    let again = match text(status, "standing") {
        "working" | "asks" | "before_you_start" => "",
        _ => "   (or --again: its step once more)",
    };
    out + &format!(
        "  Move it: workroom task move {id} STEP{again}\n  \
         Words for the next agent go at the end of either, in quotes.\n"
    )
}

/// A step's name, as the page shows it.
fn step_name(flow: &Value, id: &str) -> String {
    let mut steps = flow["steps"].as_array().into_iter().flatten();
    let name = steps.find(|s| s["id"] == id).map(|s| text(s, "name"));
    plain(name.filter(|n| !n.is_empty()).unwrap_or(id))
}

/// The item's step, and those it can be moved to where they fit in a line.
fn steps(status: &Value) -> String {
    let flow = &status["workflow"];
    let at = text(&flow["step"], "id");
    let closed = ["finished", "finishing", "done", "discarded"].contains(&text(status, "standing"));
    if at.is_empty() || closed {
        return String::new();
    }
    let steps = flow["steps"].as_array().into_iter().flatten();
    let others = steps.filter(|s| s["manual"] != false && s["id"] != at);
    let mut others = others.map(|s| text(s, "id")).collect::<Vec<_>>().join(", ");
    if others.len() > 100 {
        others = format!("see `workroom task show {} --json`", status["id"]);
    }
    let name = step_name(flow, at);
    format!("  Step:    {name} ({at})\n  Move to: {others}\n")
}

/// What was done, for a command that could not read the task after it: `did` in whole lines, then why, and what looks
/// again.
pub fn not_read(id: i64, did: &str, why: &str) -> String {
    let why = why.trim_end_matches('.');
    format!("{did}  The task could not be read afterwards: {why}.\n  Look again: workroom task show {id}\n")
}

/// What a start did that got no more answer once the task was made: `why` says what is not known, and why.
pub fn start_not_known(id: i64, why: &str) -> String {
    let why = why.trim_end_matches('.');
    format!("Made task {id}, but {why}.\n  Look again: workroom task show {id}\n")
}

/// What a Finish did, from its own answer.
pub fn finished(id: i64, merged: &Value) -> String {
    let words = plain(text(&merged["finish_line"], "words")).replace('\n', " ");
    if merged["closed"] == true {
        format!("Closed task {id}: it changed no file.\n")
    } else if merged["in_line"] != true {
        format!("Finished task {id}: its work is merged.\n")
    } else if words.is_empty() {
        format!("The Finish of task {id} is taken.\n")
    } else {
        format!("The Finish of task {id} is taken: {words}.\n")
    }
}

/// Where a chosen outcome or a move put the item, as the start of a sentence.
pub fn put(id: impl std::fmt::Display, flow: &Value, step: &str) -> String {
    format!("Task {id} was put into {}", step_name(flow, step))
}

/// What a chosen outcome or a move did: where the item went, where it is now, and whether an agent started.
pub fn moved(status: &Value) -> String {
    let (flow, moved) = (&status["workflow"], &status["moved"]);
    let id = &status["id"];
    let agent = match moved["agent_started"].as_bool() {
        Some(true) => "An agent started on it.".into(),
        Some(false) => "No agent started on it.".into(),
        None => format!("Its step still runs, and no agent has started yet.\n  Follow it: workroom task wait {id}"),
    };
    // Not said where the workflow could not be read.
    let at = match text(&flow["step"], "id") {
        "" => String::new(),
        at => format!(", and is in {} now", step_name(flow, at)),
    };
    format!(
        "{}{at}. {agent}\n{}{}",
        put(id, flow, text(moved, "step")),
        line(status),
        waiting(status, text(status, "page"))
    )
}

/// What an answer was given to, and what it was: `body` is the answer as Workroom got it.
pub fn answered(id: i64, one: &Value, body: &Value) -> String {
    let allowed = body["decision"] == "allow";
    if text(one, "kind") == "question" && allowed {
        let given: String = body["answers"]
            .as_object()
            .into_iter()
            .flatten()
            .map(|(asked, said)| {
                let said = plain(said.as_str().unwrap_or("")).replace('\n', " ");
                format!("{}    {said}\n", indented(asked, "  "))
            })
            .collect();
        return format!("Task {id} has your answer:\n{given}");
    }
    let word = if allowed { "Allowed" } else { "Refused" };
    match text(one, "kind") {
        "question" => format!("Refused to answer task {id}.\n"),
        "plan" => format!("{word} the plan of task {id}.\n"),
        _ => format!(
            "{word} for task {id}, {}:\n{}",
            plain(text(one, "tool")),
            indented(text(one, "what"), "  ")
        ),
    }
}

/// While the choice between attempts is open: how all of them stand, and the others by number and state.
fn attempts(status: &Value) -> String {
    let all = status["attempts"].as_array().map_or(&[][..], Vec::as_slice);
    if all.is_empty() {
        return String::new();
    }
    let others: String = all
        .iter()
        .filter(|a| a["task"] != status["id"])
        .map(|a| {
            format!(
                "    Attempt {}: {} (task {})\n",
                a["n"],
                plain(text(a, "says")),
                a["task"]
            )
        })
        .collect();
    format!(
        "  Work:    {}\n{others}",
        plain(text(&status["try"], "words"))
    )
}

/// Everything `workroom task show` says of a task.
pub fn show(status: &Value, page: &str) -> String {
    let mut out = line(status);
    let mut who = plain(text(status, "runs_as_name"));
    if !text(status, "agent").is_empty() {
        who = format!("{} ({who})", plain(text(status, "agent")));
    }
    if !text(status, "model").is_empty() {
        who.push_str(&format!(", model {}", plain(text(status, "model"))));
    }
    if status["hidden"] == true {
        who = "shown after you choose".into();
    }
    out.push_str(&format!(
        "  Project: {}\n  Agent:   {who}\n  Page:    {page}\n",
        plain(text(status, "project"))
    ));
    out.push_str(&steps(status));
    // Only of a task with work of its own.
    if !text(status, "commit").is_empty() {
        out.push_str(&format!("  Commit:  --head {}\n", text(status, "commit")));
    }
    if !why(status).is_empty() {
        out.push_str(&format!("  Why:     {}\n", plain(why(status))));
    }
    out.push_str(&attempts(status));
    // A turn that Workroom's end cut: how often, and whether it goes on by itself.
    let last = &status["last_turn"];
    if text(last, "state") == "interrupted" && !text(last, "outcome").is_empty() {
        out.push_str(&format!("  Cut:     {}\n", plain(text(last, "outcome"))));
    }
    out.push_str(&may_be_cut(&status["restart"]));
    out.push_str(&clashes(&status["clashes"]));
    let queued = status["queued"].as_i64().unwrap_or(0);
    if queued > 0 {
        out.push_str(&format!("  Messages that wait for its turn: {queued}\n"));
    }
    let waits = waiting(status, page) + &super::keep::waiting(status);
    if !waits.is_empty() {
        out.push_str(&format!("\n{waits}"));
    }
    let check = &status["check"];
    if !check.is_null() {
        out.push_str(&format!(
            "\n{}",
            check_words(check, text(status, "standing") == "finished")
        ));
    }
    let quick = &status["quick_check"];
    if !quick.is_null() {
        out.push_str(&quick_words(quick));
    }
    let after = &status["after_finish"];
    if !after.is_null() {
        out.push_str(&format!(
            "\nAfter Finish:\n{}",
            indented(text(after, "text"), "  ")
        ));
    }
    let errors = status["errors"].as_array().map_or(&[][..], Vec::as_slice);
    // A start that failed is said on the task alone when no turn came of it.
    let note = text(status, "note");
    let start_failed = note.starts_with("the start failed");
    if !errors.is_empty() || start_failed {
        out.push_str("\nWhat went wrong:\n");
        for e in errors {
            out.push_str(&indented(text(e, "text"), "  "));
        }
        if start_failed {
            out.push_str(&indented(note, "  "));
        }
    }
    for p in status["proposals"].as_array().into_iter().flatten() {
        out.push_str(&format!(
            "\nIt proposes a task: {} (workroom task start --idea {}, or start or dismiss it on the page)\n",
            plain(text(p, "title")),
            p["id"]
        ));
    }
    for c in status["crossings"].as_array().into_iter().flatten() {
        let named = text(c, "project_named");
        let what = if named.is_empty() {
            "It asks to answer an agent of another project".to_string()
        } else {
            format!(
                "It asks to pass a message to another project, “{}”",
                plain(named)
            )
        };
        out.push_str(&format!(
            "\n{what} (allow it or not on the page):\n{}",
            indented(text(c, "text"), "  ")
        ));
    }
    let reply = text(&status["last_reply"], "text");
    if !reply.is_empty() {
        out.push_str(&format!("\nIts last reply:\n{}", indented(reply, "  ")));
    }
    out
}

/// What a restart of Workroom that waits means for a task it would cut ([`of_restart`]): whether it is waited for
/// (a command of its that takes long runs) or not (a turn is not). A Workroom from before that says neither, and
/// waited for all that ran, longer for a turn it had cut before.
fn may_be_cut(restart: &Value) -> String {
    let Some(until) = restart["until"].as_i64() else {
        return String::new();
    };
    let usual = restart["usual"].as_i64().filter(|usual| *usual < until);
    let until = crate::engine::rest::when(until);
    let cuts = restart["cuts"].as_i64().unwrap_or(0);
    let times = crate::engine::cuts::times(cuts);
    let before = match cuts {
        0 => String::new(),
        _ => format!(" It was cut {times} before."),
    };
    match restart["waited"].as_bool() {
        // A workflow's command that its step does not let run again. It is waited for until the usual time, also
        // where the restart waits longer for another command.
        Some(true) if restart["again"] == false => format!(
            "  Restart: Workroom is about to restart, and waits until {} at the latest for the workflow's command \
             of this task. If it still runs when Workroom restarts it is cut and is not run again by itself: the \
             task says so, and waits for a person.{before}\n",
            usual
                .filter(|_| restart["cut_before"] != true)
                .map_or(until.clone(), crate::engine::rest::when)
        ),
        Some(true) if restart["cut_before"] == true => format!(
            "  Restart: Workroom is about to restart. An earlier restart ended a command like the one this task \
             runs now, so this one waits longer for it: until {until} at the latest. What still runs then is cut, \
             and the task goes on by itself after the restart.{before}\n"
        ),
        // It waits longer, but not for this command, which is waited for until the usual time (said so that it is
        // true past that time too, when only what follows the long command's end is left).
        Some(true) if usual.is_some() => format!(
            "  Restart: Workroom is about to restart. It waits for what this task runs now until {}. Past that time \
             it waits only for a command like one that an earlier restart ended, or for what follows that \
             command's end: it restarts at {until} at the latest. What still runs here then is cut, and the task \
             goes on by itself after the restart.{before}\n",
            crate::engine::rest::when(usual.unwrap_or(0))
        ),
        Some(true) => format!(
            "  Restart: Workroom is about to restart, and waits until {until} at the latest for what this task runs \
             now. What still runs then is cut, and the task goes on by itself after the restart.{before}\n"
        ),
        Some(false) => format!(
            "  Restart: Workroom is about to restart, at {until} at the latest. It waits for commands that run, not \
             for turns: what this task still runs then is cut, and goes on by itself after the restart.{before}\n"
        ),
        None => {
            let longer = match cuts {
                n if n > 0 && restart["longer"] == true => {
                    format!(" It was cut {times} before, so it is waited for longer.")
                }
                _ => String::new(),
            };
            format!(
                "  Restart: Workroom is about to restart and waits for this task until {until} at the latest. What \
                 still runs then is cut, and goes on by itself after the restart.{longer}\n"
            )
        }
    }
}

/// How many of the task's files clash with the newest version of its project now; empty where nothing is newer.
fn clashes(c: &Value) -> String {
    let count = c["count"].as_u64().unwrap_or(0);
    if c["newer"] != true {
        return String::new();
    }
    if count == 0 {
        let none = if c["more"] == true {
            "not known: too many files were changed here and in the project"
        } else {
            "none with the project's newest version"
        };
        return format!("  Clashes: {none}\n");
    }
    let files: Vec<String> = c["files"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(plain)
        .collect();
    let rest = count.saturating_sub(files.len() as u64);
    format!(
        "  Clashes: {}{count} {} with the project's newest version: {}{}\n",
        if c["more"] == true { "at least " } else { "" },
        if count == 1 { "file" } else { "files" },
        files.join(", "),
        if rest > 0 {
            format!(" and {rest} more")
        } else {
            String::new()
        }
    )
}

/// What `GET /api/restart` says of the task `id`: until when it is waited for, and how often it was cut. Null when no
/// restart waits, or the task has nothing it would cut.
pub fn of_restart(view: &Value, id: i64) -> Value {
    let waiting = &view["waiting"];
    let mut own = waiting["at_work"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|w| w["task"] == id)
        .cloned()
        .unwrap_or(Value::Null);
    if !own.is_null() {
        own["until"] = waiting["until"].clone();
        own["usual"] = waiting["usual"].clone();
    }
    own
}

/// The task's last check. Of a finished task, whose work was put together with newer work at Finish, that the check ran
/// before that is as it should be; where the project checks what goes in, "After Finish" says how that went.
fn check_words(check: &Value, finished: bool) -> String {
    let how = match text(check, "state") {
        "running" => "runs now",
        "passed" => "passed",
        "failed" => "failed",
        "unsure" => "is not known to have passed",
        "stopped" => "was stopped before its end",
        _ => "could not run",
    };
    let older = if check["current"] == true || text(check, "state") == "running" {
        ""
    } else if finished {
        " on the work as it was before Finish"
    } else {
        ", on an earlier version of the work"
    };
    let mut out = format!(
        "Check {how}{older}: {}\n",
        plain(text(check, "command")).replace('\n', " ")
    );
    out.push_str(&indented(text(check, "why"), "  "));
    out.push_str(&each_line(&output(text(check, "output")), "  | "));
    out
}

/// `1 h 9 min 5 s`: whole, so that the lines add up for whoever counts them.
pub(crate) fn lasted(secs: &Value) -> String {
    let secs = secs.as_i64().unwrap_or(0);
    let parts = [
        (secs / 3600, "h"),
        (secs / 60 % 60, "min"),
        (secs % 60, "s"),
    ];
    let mut said: Vec<String> = parts
        .iter()
        .filter(|(n, _)| *n > 0)
        .map(|(n, unit)| format!("{n} {unit}"))
        .collect();
    if said.is_empty() {
        said.push("0 s".into());
    }
    said.join(" ")
}

/// Dollars as the page writes them; what no program reported is said in its words, never as $0.
pub(crate) fn dollars(cost: &Value) -> String {
    match cost.as_f64() {
        None => "not known".into(),
        Some(n) if n > 0.0 && n < 0.1 => format!("${n:.4}"),
        Some(n) => format!("${n:.2}"),
    }
}

/// What a wait in [`times`] was for.
fn waited_for(wait: &Value) -> &str {
    match text(wait, "for") {
        "" => "not known",
        "start" => "its start",
        "answer" => "a person's answer",
        "choice" => "a person's choice in its workflow",
        "finish" => "its Finish",
        "turn_line" => "a place in the line for a turn",
        "check_line" => "a place in the line for a check",
        "finish_line" => "its place in the line to finish",
        "finish_left" => "someone to take it up after its Finish did not go in",
        "online" => "its pull request online",
        "restart" => "a restart of Workroom",
        "rest" => "its account's rest",
        "pause" => "its agent, which was paused",
        "server" => "its model server",
        // Of a Workroom of another version.
        other => other,
    }
}

/// How many characters of what ended a check a line of [`times`] has.
const MAX_ENDED_BY: usize = 120;

/// `, and 2 turns not known`: how many turns a sum of [`times`] leaves out; nothing where it has them all.
fn and_without(turns: &Value) -> String {
    match turns.as_i64().unwrap_or(0) {
        ..1 => String::new(),
        1 => ", and 1 turn not known".into(),
        n => format!(", and {n} turns not known"),
    }
}

/// A turn or a check in a line of [`times`]. `hidden`: who did it, and what it used, stays out.
fn ran(one: &Value, hidden: bool) -> String {
    let state = text(one, "state");
    if one["what"] == "check" {
        let which = if one["quick"] == true {
            "the quick check"
        } else {
            "the project's check"
        };
        let which = format!("{which} {}", one["check"]);
        if one["goes_on"] == true {
            return which + ", which goes on below";
        }
        let how = match state {
            "running" => "not over yet",
            "nothing" => "found nothing",
            "found" => "found something",
            "unsure" => "not known to have passed",
            "error" => "came to no end of its own",
            "dropped" | "cut" => "was ended",
            other => other,
        };
        let by = match text(one, "ended_by") {
            "" => return format!("{which}, {how}"),
            "restart" => return format!("{which}, was ended by a restart of Workroom"),
            by => plain(by).replace('\n', " "),
        };
        let how = if state == "stopped" { "was ended" } else { how };
        // Some name all that could help; the line has room for what it was. `--json` has the whole.
        let short: String = by.chars().take(MAX_ENDED_BY).collect();
        let more = if short.len() < by.len() { "…" } else { "" };
        return format!("{which}, {how}: {short}{more}");
    }
    let mut out = format!("turn {}", one["turn"]);
    if !text(one, "agent").is_empty() {
        out.push_str(&format!(" by {}", plain(text(one, "agent"))));
    }
    if !text(one, "step").is_empty() {
        out.push_str(&format!(" in the step {}", plain(text(one, "step"))));
    }
    if one["goes_on"] == true {
        return out + ", which goes on below";
    }
    let how = if state == "running" {
        "not over yet"
    } else {
        state
    };
    out.push_str(&format!(", {how}"));
    if !hidden {
        out.push_str(&format!(", cost {}", dollars(&one["cost_usd"])));
        if let Some(tokens) = tokens(one) {
            out.push_str(&format!(", {tokens}"));
        }
    }
    out
}

/// `used 41 tools and waited 27 min 3 s for tools; ...`: what a turn's line says of its tools; none where it is not known.
fn tools(line: &Value) -> Option<String> {
    let used = line["tools_used"].as_i64()?;
    let not_back = line["tools_not_back"].as_i64().unwrap_or(0);
    let longest = &line["longest_tool"];
    let waited = lasted(&line["tools_seconds"]);
    let s = |n: i64| if n == 1 { "" } else { "s" };
    // A tool is counted where it began: one of these may go on below, and what was waited for may have begun above.
    let mut out = match (used, longest.is_null()) {
        (0, true) if not_back == 0 => return Some("started no tool".into()),
        (0, _) => format!("waited {waited} for what it had begun above"),
        (n, true) => {
            let each = if n == 1 { "" } else { "each " };
            let ended = line["goes_on"] != true && not_back == 0;
            let here = if ended { "" } else { " in this part" };
            format!("used {n} tool{}, {each}for under a second{here}", s(n))
        }
        (n, false) => format!("used {n} tool{} and waited {waited} for tools", s(n)),
    };
    let without = lasted(&line["without_tools_seconds"]);
    out.push_str(&format!("; no tool ran for {without}"));
    if !longest.is_null() {
        let took = lasted(&longest["seconds"]);
        out.push_str(&format!("; the longest took {took}"));
        // Neither is told of a hidden attempt.
        if !text(longest, "tool").is_empty() {
            let [tool, asked] = ["tool", "asked"].map(|k| plain(text(longest, k)));
            out.push_str(&format!(": {tool}, {asked}"));
        }
    }
    if not_back > 0 {
        let how = match (text(line, "state"), line["open"] == true) {
            ("running", true) if not_back == 1 => "still runs",
            ("running", true) => "still run",
            // It waits for a person's answer meanwhile.
            ("running", false) => "not back yet",
            _ => "did not come back",
        };
        out.push_str(&format!("; {not_back} tool{} {how}", s(not_back)));
    }
    Some(out)
}

/// `342 thousand tokens new, 8.1 million from the cache, 23 thousand written`: the kinds that are known; none for none.
fn tokens(of: &Value) -> Option<String> {
    let count = |n: i64| {
        let (by, unit) = match n {
            ..1_000 => return n.to_string(),
            1_000..999_950 => (1e3, "thousand"),
            // Not "1000 thousand", to which it would be rounded.
            _ => (1e6, "million"),
        };
        let short = format!("{:.1}", n as f64 / by);
        format!("{} {unit}", short.trim_end_matches(".0"))
    };
    let kinds = [
        ("new_tokens", "new"),
        ("cached_tokens", "from the cache"),
        ("written_tokens", "written"),
    ];
    let mut said = Vec::new();
    for (key, kind) in kinds {
        if let Some(n) = of[key].as_i64() {
            let word = if said.is_empty() { "tokens " } else { "" };
            said.push(format!("{} {word}{kind}", count(n)));
        }
    }
    (!said.is_empty()).then(|| said.join(", "))
}

/// The ideas that wait, oldest first: number, since when, project, title, and the task whose agent proposed it.
pub fn ideas(ideas: &[Value]) -> String {
    if ideas.is_empty() {
        return "No idea waits.\n".into();
    }
    let line = |p: &Value| {
        let since = crate::engine::rest::when(p["ts"].as_i64().unwrap_or(0));
        let [project, title, from] =
            ["project", "title", "from_title"].map(|key| plain(text(p, key)).replace('\n', " "));
        let (id, task) = (&p["id"], &p["from_task"]);
        format!("  #{id}  {since}  {project}  {title}  (from task {task}, {from})\n")
    };
    ideas.iter().map(line).collect()
}

/// Where a task's time and money went: a line for each stretch, then the sums.
pub fn times(v: &Value) -> String {
    let hidden = v["hidden"] == true;
    let when = |ts: &Value| crate::engine::rest::when(ts.as_i64().unwrap_or(0));
    let mut out = format!(
        "Task {} ({}), from {} until {}:\n\n",
        v["id"],
        plain(text(v, "title")).replace('\n', " "),
        when(&v["from"]),
        if v["ended"] == true {
            format!("it ended, {}", when(&v["to"]))
        } else {
            "now".into()
        }
    );
    for line in v["lines"].as_array().into_iter().flatten() {
        let mut said = match text(line, "what") {
            "wait" if line["for"].is_null() => "nothing ran; why is not known".into(),
            "wait" => format!("waited for {}", waited_for(line)),
            _ => ran(line, hidden),
        };
        for other in line["beside"].as_array().into_iter().flatten() {
            said.push_str(&format!("; at the same time {}", ran(other, hidden)));
        }
        if line["open"] == true {
            said.push_str(" (until now)");
        }
        let (from, lasted) = (when(&line["from"]), lasted(&line["seconds"]));
        out.push_str(&format!("{from}  {lasted:>15}  {said}\n"));
        if let Some(tools) = tools(line) {
            let under = from.chars().count() + 21;
            out.push_str(&format!("{:under$}{tools}\n", ""));
        }
    }
    let sums = &v["sums"];
    let mut worked = lasted(&sums["agents_seconds"]);
    if !sums["tools_seconds"].is_null() {
        let tools = lasted(&sums["tools_seconds"]);
        let without = and_without(&sums["turns_tools_not_known"]);
        worked.push_str(&format!(", {tools} of it waiting for tools{without}"));
    }
    let reasons: Vec<String> = sums["waited_for"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|w| format!("{} {}", lasted(&w["seconds"]), waited_for(w)))
        .collect();
    let most = if reasons.is_empty() {
        String::new()
    } else {
        format!(" (most of it: {})", reasons.join(", "))
    };
    out.push_str(&format!(
        "\nAgents worked: {worked}\nChecks ran:    {} while no agent worked, {} beside a turn\nWaited:        {}{most}\nIn all:        {}\n",
        lasted(&sums["checks_seconds"]),
        lasted(&sums["checks_beside_seconds"]),
        lasted(&sums["waited_seconds"]),
        lasted(&sums["all_seconds"]),
    ));
    if let Some(tokens) = tokens(sums).filter(|_| !hidden) {
        let without = and_without(&sums["turns_without_tokens"]);
        out.push_str(&format!("Used in all:   {tokens}{without}\n"));
    }
    let mut cost = dollars(&sums["cost_usd"]);
    if hidden {
        cost = "hidden, as who did it is, until you choose".into();
    } else if !sums["cost_usd"].is_null() {
        cost.push_str(&and_without(&sums["turns_without_cost"]));
        cost.push_str(&match sums["searches_without_cost"].as_i64() {
            None | Some(0) => String::new(),
            Some(1) => ", and 1 search not known".into(),
            Some(n) => format!(", and {n} searches not known"),
        });
    }
    out.push_str(&format!("Cost in all:   {cost}\n"));
    if !text(sums, "no_cost").is_empty() {
        out.push_str(&indented(text(sums, "no_cost"), "  "));
    }
    out
}

/// The quick check that Workroom ran after a turn, which is no check: when the one of all the work comes is said with it.
fn quick_words(quick: &Value) -> String {
    let mut out = format!(
        "\nNot checked in full: {}\n  The quick check: {}\n",
        plain(text(quick, "words")),
        plain(text(quick, "command")).replace('\n', " ")
    );
    out.push_str(&indented(text(quick, "why"), "  "));
    out.push_str(&each_line(&output(text(quick, "output")), "  | "));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_finish_whose_task_could_not_be_read_after_it_says_what_it_did() {
        let said = |merged: Value| finished(5, &merged);
        assert_eq!(
            said(json!({"ok": true, "merge_commit": "abc"})),
            "Finished task 5: its work is merged.\n"
        );
        assert_eq!(
            said(json!({"closed": true})),
            "Closed task 5: it changed no file.\n"
        );
        assert_eq!(
            said(json!({"in_line": true, "finish_line": {"words": "Second in the line"}})),
            "The Finish of task 5 is taken: Second in the line.\n"
        );
        assert_eq!(
            not_read(5, &said(json!({"in_line": true})), "it restarts."),
            "The Finish of task 5 is taken.\n  The task could not be read afterwards: it restarts.\n  Look again: workroom task show 5\n"
        );
    }

    #[test]
    fn a_task_put_aside_says_so_beside_where_it_stands() {
        let said = |until: i64| {
            stands(
                &json!({"id": 5, "title": "T", "standing": "ready", "move": {"who": "", "later": {"since": 1, "until": until}}}),
            )
        };
        assert!(
            said(0).ends_with(", put aside until something happens on it"),
            "{}",
            said(0)
        );
        assert!(
            said(1_700_000_000).contains(", put aside until 2023-11-1"),
            "{}",
            said(1_700_000_000)
        );
    }

    #[test]
    fn a_move_does_not_hide_a_finish_that_is_owed_and_what_is_from_outside_is_let_in_on_the_page() {
        let mut status = json!({"id": 5, "title": "T", "standing": "sent_back", "kept_out": {"why": "its check failed"},
            "moved": {"step": "a", "agent_started": false}, "waiting": [{"kind": "workflow", "what": "Read it"}],
            "workflow": {"step": {"id": "a"}, "steps": [{"id": "a", "name": "Reading"}], "offered": [{"word": "ok", "to": "a"}]}});
        let said = moved(&status);
        assert!(said.contains("workroom task finish 5\n"), "{said}");
        assert!(said.contains("task choose 5 ok   (goes on to Reading)\n"));
        // `--again` is named only where Workroom takes it.
        assert!(said.contains("task move 5 STEP   (or --again: its step once more)\n"));
        for refused in ["working", "asks", "before_you_start"] {
            status["standing"] = json!(refused);
            let said = waiting(&status, "PAGE");
            assert!(said.contains("task move 5 STEP\n"), "{refused}: {said}");
        }
        status["workflow"]["held"] = json!(true);
        assert!(waiting(&status, "PAGE").ends_with("Decide on the page: PAGE\n"));
    }

    #[test]
    fn where_the_time_went_is_said_line_by_line_and_a_hidden_attempt_names_nobody() {
        let mut v = json!({"id": 5, "title": "T", "from": 0, "to": 4150, "ended": false, "hidden": false,
            "lines": [
                {"what": "turn", "turn": 7, "agent": "Ada", "step": "build", "state": "done", "cost_usd": null, "tokens": 8142000,
                 "new_tokens": 999950, "cached_tokens": 8142000, "written_tokens": 23000, "from": 0, "seconds": 4145,
                 "beside": [{"what": "check", "check": 168, "quick": true, "state": "found"}]},
                {"what": "wait", "for": null, "from": 4145, "seconds": 5, "open": true}],
            "sums": {"agents_seconds": 4145, "checks_seconds": 0, "checks_beside_seconds": 62, "waited_seconds": 5, "all_seconds": 4150,
                "new_tokens": 1234567, "cached_tokens": null, "written_tokens": 12345,
                "waited_for": [{"for": null, "seconds": 5}], "cost_usd": 1.5, "turns_without_cost": 1, "no_cost": "it names none"}});
        let said = times(&v);
        for words in [
            "1 h 9 min 5 s  turn 7 by Ada in the step build, done, cost not known, 1 million tokens new, 8.1 million from the cache, 23 thousand written; at the same time the quick check 168, found something\n",
            "Checks ran:    0 s while no agent worked, 1 min 2 s beside a turn\n",
            "Used in all:   1.2 million tokens new, 12.3 thousand written\n",
            "5 s  nothing ran; why is not known (until now)\n",
            "Waited:        5 s (most of it: 5 s not known)\nIn all:        1 h 9 min 10 s\n",
            "Cost in all:   $1.50, and 1 turn not known\n  it names none\n",
        ] {
            assert!(said.contains(words), "{words}: {said}");
        }
        let mut numbers = said.split(|c: char| !c.is_ascii_digit());
        assert!(numbers.all(|n| n.len() <= 4), "{said}");
        for (without, said) in [(0, ""), (1, ", and 1 turn not known")] {
            v["sums"]["turns_without_tokens"] = json!(without);
            let line =
                format!("Used in all:   1.2 million tokens new, 12.3 thousand written{said}\n");
            assert!(times(&v).contains(&line), "{line}");
        }
        assert!(!said.contains(" tool"), "{said}");
        let long = json!({"seconds": 1025, "tool": "wait_for", "asked": "make test"});
        for (used, seconds, longest, not_back, state, words) in [
            (0, 0, Value::Null, 0, "done", "started no tool\n"),
            (3, 0, Value::Null, 0, "done", "used 3 tools, each for under a second; no tool ran for 1 h 9 min 5 s\n"),
            // A person was asked about it: it runs in the turn's next line, where another tool is counted.
            (1, 0, Value::Null, 0, "goes on", "used 1 tool, for under a second in this part; no tool ran for 1 h 9 min 5 s\n"),
            (1, 1200, json!({"seconds": 1200, "tool": "Bash", "asked": "cargo test"}), 0, "done", "used 1 tool and waited 20 min for tools; no tool ran for 49 min 5 s; the longest took 20 min: Bash, cargo test\n"),
            (2, 0, Value::Null, 1, "running", "used 2 tools, each for under a second in this part; no tool ran for 1 h 9 min 5 s; 1 tool not back yet\n"),
            (41, 1623, long.clone(), 1, "stopped", "used 41 tools and waited 27 min 3 s for tools; no tool ran for 42 min 2 s; the longest took 17 min 5 s: wait_for, make test; 1 tool did not come back\n"),
            (0, 1025, json!({"seconds": 1025, "tool": null}), 2, "running", "waited 17 min 5 s for what it had begun above; no tool ran for 52 min; the longest took 17 min 5 s; 2 tools not back yet\n"),
        ] {
            let new = json!({"tools_used": used, "tools_seconds": seconds, "without_tools_seconds": 4145 - seconds,
                "longest_tool": longest, "tools_not_back": not_back, "state": state, "goes_on": state == "goes on"});
            let line = v["lines"][0].as_object_mut().unwrap();
            line.extend(new.as_object().unwrap().clone());
            let said = times(&v);
            assert!(said.contains(&format!("   {words}")), "{words}: {said}");
        }
        v["lines"][0]["open"] = json!(true);
        assert!(times(&v).contains("; 2 tools still run\n"));
        v["sums"]["tools_seconds"] = json!(1623);
        v["sums"]["turns_tools_not_known"] = json!(1);
        assert!(times(&v).contains("Agents worked: 1 h 9 min 5 s, 27 min 3 s of it waiting for tools, and 1 turn not known\n"));
        v["lines"][1]["for"] = json!("finish");
        assert!(times(&v).contains("waited for its Finish"));
        v["hidden"] = json!(true);
        assert!(times(&v).contains("Cost in all:   hidden") && !times(&v).contains("tokens"));
    }

    #[test]
    fn a_check_is_named_by_its_number_and_says_what_ended_it_where_that_was_kept() {
        let said = |state: &str, by: Value, goes_on: bool| {
            let check = json!({"what": "check", "check": 824, "quick": false, "state": state, "ended_by": by, "goes_on": goes_on});
            ran(&check, false)
        };
        let named = "the project's check 824, ";
        for (state, by, how) in [
            ("passed", Value::Null, "passed"),
            (
                "cut",
                json!("restart"),
                "was ended by a restart of Workroom",
            ),
            (
                "dropped",
                json!("it was settled"),
                "was ended: it was settled",
            ),
            ("dropped", Value::Null, "was ended"),
            ("error", Value::Null, "came to no end of its own"),
            ("error", json!("a\nb"), "came to no end of its own: a b"),
            ("stopped", Value::Null, "stopped"),
            ("stopped", json!("settled"), "was ended: settled"),
        ] {
            assert_eq!(said(state, by, false), format!("{named}{how}"));
        }
        let long = said("error", json!("é".repeat(MAX_ENDED_BY + 1)), false);
        assert!(long.ends_with(&format!(": {}…", "é".repeat(MAX_ENDED_BY))));
        let first = said("passed", Value::Null, true);
        assert_eq!(first, format!("{named}which goes on below"));
        // A turn of which no kind is known says nothing of tokens.
        let turn =
            json!({"what": "turn", "turn": 7, "state": "done", "cost_usd": 1.5, "tokens": null});
        assert_eq!(ran(&turn, false), "turn 7, done, cost $1.50");
    }

    #[test]
    fn a_quick_check_does_not_read_like_a_check() {
        let words = "quick check found nothing; the full check runs when you press Finish";
        let quick = json!({"id": 5, "title": "T", "standing": "ready",
            "quick_check": {"state": "nothing", "words": words, "command": "sh words.sh", "why": "", "output": ""}});
        assert!(standing(&quick).contains(words));
        let mut makers = quick.clone();
        makers["move"] = json!({"who": "maker"});
        assert_eq!(
            standing(&makers),
            format!("its work is ready to finish; {words}")
        );
        let said = show(&quick, "PAGE");
        assert!(
            said.contains(&format!(
                "Not checked in full: {words}\n  The quick check: sh words.sh\n"
            )),
            "{said}"
        );
        assert!(!said.contains("Check passed") && !said.contains("passed"));
        // An item whose step waits for it says so, and one whose step waits for the full check says what it always did.
        let waits = |what: &str| standing(&json!({"standing": "working", "step_waits": what}));
        assert_eq!(
            waits("run_quick_check"),
            "waiting in its step for the project's quick check"
        );
        assert_eq!(waits("run_check"), "working");
        // With no quick check told of, it is as it was.
        assert_eq!(
            standing(&json!({"standing": "ready"})),
            "ready for you to finish"
        );
    }

    #[test]
    fn a_task_a_person_merges_online_says_so_wherever_it_waits_for_them() {
        for word in ["ready", "decide", "quick_check_found", "check_failed"] {
            let mut status = json!({"standing": word, "person_merges": null});
            let at = standing(&status);
            status["person_merges"] = json!("prices.csv");
            assert_eq!(
                standing(&status),
                format!("{at}; a person merges it online, because it changes prices.csv")
            );
        }
    }

    #[test]
    fn work_that_went_in_although_its_check_had_not_passed_says_so() {
        let said =
            |at: &str, check: Value| standing(&json!({"standing": at, "went_in_check": check}));
        let failed = json!({"words": "failed"});
        assert_eq!(
            said("finished", failed.clone()),
            "finished: its work is in the project, although its check failed"
        );
        assert_eq!(
            said("finishing", failed),
            "its work is in the project, although its check failed; the project's command after Finish runs"
        );
        assert_eq!(
            said("finished", Value::Null),
            "finished: its work is in the project"
        );
    }

    #[test]
    fn a_finished_tasks_check_from_before_finish_does_not_read_like_a_fault() {
        let check =
            |current: bool| json!({"state": "passed", "current": current, "command": "make check"});
        assert_eq!(
            check_words(&check(false), true),
            "Check passed on the work as it was before Finish: make check\n"
        );
        assert_eq!(
            check_words(&check(true), true),
            "Check passed: make check\n"
        );
        assert_eq!(
            check_words(&check(false), false),
            "Check passed, on an earlier version of the work: make check\n"
        );
    }

    #[test]
    fn a_task_whose_command_an_earlier_restart_ended_is_told_the_restart_waits_longer() {
        let own = |waited: bool, before: bool| json!({"until": 0, "cuts": 0, "waited": waited, "cut_before": before});
        let said = may_be_cut(&own(true, true));
        assert!(
            said.starts_with(
                "  Restart: Workroom is about to restart. An earlier restart ended a command like the one this \
                 task runs now, so this one waits longer for it: until "
            ) && said.ends_with(
                " at the latest. What still runs then is cut, and the task goes on by itself after the restart.\n"
            ),
            "{said}"
        );
        assert!(may_be_cut(&own(true, false)).contains("and waits until "));
        // A task whose own command was not cut before is told the usual time for it, where the restart waits
        // longer for another's.
        let other = may_be_cut(
            &json!({"until": 7200, "usual": 600, "cuts": 0, "waited": true, "cut_before": false}),
        );
        assert!(
            other.contains("It waits for what this task runs now until ")
                && other.contains("Past that time it waits only for a command like one that an earlier restart ended"),
            "{other}"
        );
        // A workflow's command is waited for until the usual time, and is not said to go on.
        let flow = may_be_cut(
            &json!({"until": 7200, "usual": 600, "cuts": 0, "waited": true, "again": false}),
        );
        assert!(
            flow.contains("for the workflow's command of this task. If it still runs when Workroom restarts it is cut")
                && !flow.contains(&crate::engine::rest::when(7200)),
            "{flow}"
        );
        // A task that is not waited for is told nothing of it.
        assert!(
            may_be_cut(&own(false, true)).contains("It waits for commands that run, not for turns")
        );
    }

    #[test]
    fn what_clashes_is_said_once_the_project_has_something_newer() {
        let said = |newer: bool, count: u64, files: &[&str], more: bool| {
            clashes(&json!({"newer": newer, "count": count, "files": files, "more": more}))
        };
        // An older Workroom does not say it.
        assert_eq!(clashes(&Value::Null), "");
        assert_eq!(said(false, 0, &[], false), "");
        assert!(said(true, 0, &[], false).starts_with("  Clashes: none with"));
        assert!(said(true, 0, &[], true).starts_with("  Clashes: not known: "));
        assert_eq!(
            said(true, 1, &["a\u{1b}.txt"], false),
            "  Clashes: 1 file with the project's newest version: a<U+001B>.txt\n"
        );
        assert_eq!(
            said(true, 30, &["a.txt", "b.txt"], true),
            "  Clashes: at least 30 files with the project's newest version: a.txt, b.txt and 28 more\n"
        );
    }

    #[test]
    fn a_finish_that_did_not_go_in_says_why_and_how_to_finish_again() {
        let mut status = json!({"id": 5, "title": "T", "standing": "sent_back",
            "kept_out": {"why": "a check failed online", "mended": true},
            "finish_line": {"state": "online", "words": "An earlier part of it is online", "url": "https://x/7"}});
        assert_eq!(
            line(&status),
            "Task 5 (T): its Finish did not go in: a check failed online. It was mended since.\n  \
             Finish it again: workroom task finish 5\n  https://x/7\n"
        );
        status["kept_out"]["mended"] = json!(false);
        assert!(!line(&status).contains("mended"));
    }

    #[test]
    fn a_choice_that_waits_is_said_before_all_else_the_task_stands_at() {
        for word in ["ready", "failed", "restarting", "online_back", "sent_back"] {
            let status = json!({"id": 5, "title": "T", "standing": word, "choice_waits": true, "person_merges": "a",
                "kept_out": {"why": "W"}, "finish_line": {"state": "left", "kind": "choose", "words": "W"}});
            assert_eq!(
                line(&status),
                "Task 5 (T): its update waits for you to choose which version of a file to keep.\n",
                "{word}"
            );
            assert_eq!(wait_code(&status), NEEDS_AN_ANSWER, "{word}");
        }
    }

    #[test]
    fn a_wait_ends_well_only_when_the_work_is_there() {
        let code = |word: &str| wait_code(&json!({ "standing": word }));
        for word in ["ready", "answer", "ended", "answered", "finished", "done"] {
            assert_eq!(code(word), 0, "{word}");
        }
        // Finished work that was sent back is never told as done.
        for word in [
            "asks",
            "held",
            "decide",
            "not_started",
            "before_you_start",
            "sent_back",
            "online_back",
            "check_unsure",
            "agent_paused",
        ] {
            assert_eq!(code(word), NEEDS_AN_ANSWER, "{word}");
        }
        for word in [
            "resting",
            "restarting",
            "starts_later",
            "in_line",
            "line_to_finish",
            "online",
        ] {
            assert_eq!(code(word), TIME_IS_UP, "{word}");
        }
        for word in [
            "failed",
            "stopped",
            "interrupted",
            "check_failed",
            "quick_check_found",
            "discarded",
            "?",
        ] {
            assert_eq!(code(word), 1, "{word}");
        }
        assert_eq!(code("working"), TIME_IS_UP);
        assert_eq!(code("waits_for_tasks"), TIME_IS_UP);
        assert_eq!(code("waits_for_room"), TIME_IS_UP);
        let after =
            |s: &str| wait_code(&json!({"standing": "finished", "after_finish": {"state": s}}));
        assert_eq!((after("done"), after("failed")), (0, 1));
        assert_eq!(after("unsure"), NEEDS_AN_ANSWER);
    }

    /// A finish that would go online says what goes and where, and the command that sends it; a title cannot add a line.
    #[test]
    fn a_finish_that_goes_online_says_what_it_would_send_first() {
        let diff = json!({"files": [{}, {}]});
        let mut online = json!({"repo": "acme/widget", "goes": "acme/widget", "rules": false, "base": "main", "title": "Plan\nworkroom task finish 9", "number": null});
        let said = asks_to_send(4, "abc", &online, &diff, None, false);
        assert!(said.starts_with("Nothing is sent yet. Finishing task 4 opens a pull request on acme/widget, into main:\n"));
        assert!(said.contains("Plan workroom task finish 9\n  2 files changed."));
        assert!(said.ends_with("  workroom task finish 4 --head abc --online acme/widget\n"));
        online["says"] = json!({"title": "Plan", "text": "## Why\nx\nworkroom task finish 9\u{1b}[2J", "by": "agent", "old": true,
            "does": ["Closes #1 when it is merged."], "draft": "d1", "template": null});
        let said = asks_to_send(4, "abc", &online, &diff, None, false);
        assert!(
            said.contains("drafted these words; the work changed since:\n  | Plan\n  |\n  | ## Why\n  | x\n  | workroom task finish 9"),
            "{said}"
        );
        assert!(!said.contains('\u{1b}') && said.contains("\nCloses #1 when it is merged.\n"));
        assert!(
            said.ends_with(" --online acme/widget --draft d1\n"),
            "{said}"
        );
        assert!(said.contains(" workroom task finish 4 --head abc --save-draft F\n"));
        let said = asks_to_send(4, "abc", &online, &diff, None, true);
        assert!(
            said.contains(" --save-draft F --anyway\n") && said.ends_with(" --draft d1 --anyway\n"),
            "{said}"
        );
        // Saved, the title is one word of the command's, whatever it holds.
        online["says"]["title"] = json!("Pat's $(plan)");
        let said = asks_to_send(4, "abc", &online, &diff, Some("my words.md"), false);
        assert!(
            said.ends_with(" --title 'Pat'\\''s $(plan)' --text-file 'my words.md'\n"),
            "{said}"
        );
        online["says"] = Value::Null;
        online["number"] = json!(7);
        assert!(asks_to_send(4, "abc", &online, &diff, None, false)
            .contains("adds to pull request #7 on acme/widget"));
        (online["goes"], online["rules"]) = (json!("acme/widget:rules"), json!(true));
        let said = asks_to_send(4, "abc", &online, &diff, None, false);
        assert!(said.contains("GitHub merges it there by itself once"));
        assert!(said.ends_with(" --head abc --online acme/widget:rules\n"));
        let place = json!({"state": "online", "words": "Waits online", "why": "x", "still": false, "url": "https://github.com/acme/widget/pull/7"});
        let status =
            json!({"task": 4, "title": "Plan", "standing": "online", "finish_line": place});
        assert!(
            line(&status)
                .contains("Waits online.\n  x.\n  https://github.com/acme/widget/pull/7\n"),
            "{}",
            line(&status)
        );
    }

    #[test]
    fn a_task_that_waits_online_for_the_person_says_how_to_take_it_on() {
        let finish = "  Take it on: workroom task finish 5\n";
        let first = "  Take it on: workroom task update 5, then workroom task finish 5\n";
        for (state, kinds, way) in [
            ("online", "off closed elsewhere", finish),
            ("online", "clash behind added", first),
            ("online", "person merged", ""),
            ("left", "check refused changed combined", finish),
            ("left", "clash choice choose", first),
        ] {
            for kind in kinds.split(' ') {
                let status = json!({"id": 5, "title": "T", "standing": "online_back",
                    "finish_line": {"state": state, "words": "W", "kind": kind}});
                assert_eq!(line(&status), format!("Task 5 (T): W.\n{way}"), "{kind}");
                assert!(state == "online" || back(&status).is_some_and(|b| b.0.is_empty()));
            }
        }
        assert_eq!(
            asks_to_merge(5, "abc", "acme/widget:rules", "https://x/7"),
            "Nothing is sent yet. Finishing task 5 has GitHub merge its pull request on acme/widget by itself again, once the \
             repository's rules are met:\n  https://x/7\nDo it with:\n  workroom task finish 5 --head abc --online acme/widget:rules\n"
        );
    }

    /// The three endings say what became of the work, and none reads as another.
    #[test]
    fn each_ending_says_what_became_of_the_work() {
        let said = |word: &str| standing(&json!({ "standing": word })).to_string();
        let ends = [said("finished"), said("done"), said("discarded")];
        assert!(ends[0].contains("in the project"));
        assert!(ends[1].contains("nothing to bring in"));
        assert_eq!(ends[2], "discarded");
        assert!(!ends.iter().any(|e| e.contains("done")), "{ends:?}");
    }

    /// Ten tasks at rest, two of them the person's: the list says two, and names who the others wait for.
    #[test]
    fn the_list_keeps_apart_what_waits_for_somebody_else() {
        let task = |id: i64, who: &str, more: Value| {
            let mut t = json!({"id": id, "title": format!("T{id}"), "project": "p", "standing": "ready",
                "move": {"who": who, "words": "", "seen": null, "quiet": false}});
            for (k, v) in more.as_object().unwrap() {
                t["move"][k] = v.clone();
            }
            t
        };
        let held = json!({"words": "waiting for night-build", "since": 1_690_000_000, "seen": 1_700_000_000});
        let mut tasks: Vec<Value> = (3..=10).map(|n| task(n, "maker", held.clone())).collect();
        tasks.push(task(1, "you", json!({})));
        tasks.push(task(
            2,
            "you",
            json!({"words": "night-build has not looked since", "seen": 1_700_000_000, "quiet": true}),
        ));
        let out = list(&tasks);
        let (mine, others) = out.split_once("Waiting for someone else (8)").unwrap();
        assert!(mine.starts_with("Waiting for you (2)\n"), "{out}");
        assert!(mine.contains("night-build has not looked since 2023-11-1"));
        // Each with since when it waits, and when who it waits for was last heard of.
        assert_eq!(
            others
                .matches("waiting for night-build since 2023-07-2")
                .count(),
            8,
            "{out}"
        );
        assert_eq!(others.matches("(last seen 2023-11-1").count(), 8, "{out}");
        assert!(!others.contains("ready for you"), "{out}");
    }

    #[test]
    fn a_wait_says_its_own_reason() {
        let said = |standing: &str, key: &str, what: Value| {
            show(
                &json!({"id": 5, "title": "t", "standing": standing, key: what}),
                "PAGE",
            )
        };
        let restart = json!({"for": "restart", "words": "goes on after the restart",
            "why": "Workroom was restarted for an update. This task goes on by itself."});
        let out = said("restarting", "waits", restart);
        assert!(
            out.starts_with(
                "Task 5 (t): Workroom was restarted for an update. This task goes on by itself.\n"
            ),
            "{out}"
        );
        assert!(
            !out.contains("limit") && !out.contains("resting") && !out.contains("Why:"),
            "{out}"
        );
        let refused = json!({"for": "refused", "words": "tries again at NOON", "why": "It could not start: no budget left."});
        let out = said("starts_later", "waits", refused);
        assert!(
            out.contains("could not start yet, tries again at NOON.\n")
                && out.contains("Why:     It could not start: no budget left."),
            "{out}"
        );
        let room = json!({"for": "turns", "why": "this machine runs one turn at once"});
        let out = said("in_line", "line", room);
        assert!(
            out.contains("waiting in line for room to start.\n")
                && out.contains("Why:     this machine runs one turn at once"),
            "{out}"
        );
        let paused = json!({"for": "held", "why": "the project \"p\" is paused"});
        let out = said("in_line", "line", paused);
        assert!(
            out.contains("waiting in line: the project \"p\" is paused.\n")
                && !out.contains("room"),
            "{out}"
        );
        let full = json!({"for": "step", "words": "Waiting for room in Building: 2 ahead of it",
            "why": "At most 3 items may be there at once."});
        let out = said("waits_for_room", "line", full);
        assert!(
            out.starts_with("Task 5 (t): waiting for room in Building: 2 ahead of it.\n")
                && out.contains("Why:     At most 3 items may be there at once."),
            "{out}"
        );
        let limit = json!({"for": "limit", "why": "Its next turn starts by itself at NOON."});
        let out = said("resting", "waits", limit);
        assert!(
            out.contains("usage limit resets.\n")
                && out.contains("Why:     Its next turn starts by itself at NOON."),
            "{out}"
        );
    }

    #[test]
    fn an_agents_words_cannot_change_what_the_terminal_shows() {
        let sly = "rm -rf /\x1b[2K\rls \u{202e}fdp\x07";
        assert_eq!(
            plain(sly),
            "rm -rf /<U+001B>[2K<U+000D>ls <U+202E>fdp<U+0007>"
        );
        assert_eq!(output(sly), "rm -rf /[2Kls fdp");
        let said = waiting(
            &json!({"id": 5, "waiting": [{"request": 9, "kind": "permission", "tool": "Bash", "what": sly}]}),
            "PAGE",
        );
        assert!(!said.contains(['\x1b', '\r']) && said.contains("rm -rf /<U+001B>"));
        assert!(said.contains("written out here"), "{said}");
        assert!(
            said.contains("workroom task answer 5 --request 9 --allow"),
            "{said}"
        );
    }

    #[test]
    fn two_requests_at_once_are_each_named_by_number() {
        let ask =
            |n: i64| json!({"request": n, "kind": "permission", "tool": "Bash", "what": "ls"});
        let said = waiting(&json!({"id": 5, "waiting": [ask(9), ask(10)]}), "PAGE");
        assert!(said.contains("--request 9 --allow") && said.contains("--request 10 --allow"));
    }

    #[test]
    fn an_answer_says_what_it_was_given_to() {
        let bash =
            json!({"request": 9, "kind": "permission", "tool": "Bash", "what": "ls\x1b[2K\nrm x"});
        let said = |one: &Value, body: Value| answered(5, one, &body);
        assert_eq!(
            said(&bash, json!({"decision": "allow"})),
            "Allowed for task 5, Bash:\n  ls<U+001B>[2K\n  rm x\n"
        );
        assert!(said(&bash, json!({"decision": "deny"})).starts_with("Refused for task 5, Bash:"));
        let plan = json!({"request": 9, "kind": "plan", "what": "First this"});
        assert_eq!(
            said(&plan, json!({"decision": "allow"})),
            "Allowed the plan of task 5.\n"
        );
        let question = json!({"request": 9, "kind": "question"});
        assert_eq!(
            said(
                &question,
                json!({"decision": "allow", "answers": {"Which colour?": "Blue"}})
            ),
            "Task 5 has your answer:\n  Which colour?\n    Blue\n"
        );
        assert_eq!(
            said(&question, json!({"decision": "deny"})),
            "Refused to answer task 5.\n"
        );
    }

    #[test]
    fn a_task_a_restart_may_cut_says_until_when_and_that_it_goes_on() {
        let view = json!({"waiting": {"until": 1_800_000_000, "at_work": [
            {"task": 5, "cuts": 2, "longer": true}, {"task": 6, "cuts": 0, "longer": false}]}});
        let said = |id: i64| {
            let last = if id == 5 {
                json!({"state": "interrupted", "outcome": "A restart cut it, twice in a row now; it goes on by itself"})
            } else {
                Value::Null
            };
            show(
                &json!({"id": id, "standing": "working", "last_turn": last, "restart": of_restart(&view, id)}),
                "PAGE",
            )
        };
        let until = crate::engine::rest::when(1_800_000_000);
        for id in [5, 6] {
            let said = said(id);
            assert!(
                said.contains(&format!("until {until} at the latest")),
                "{said}"
            );
            assert!(said.contains("goes on by itself after the restart"));
        }
        assert!(said(5).contains("cut twice before, so it is waited for longer"));
        assert!(said(5).contains("Cut:     A restart cut it, twice in a row now"));
        assert!(!said(6).contains("Cut:") && !said(6).contains("longer"));
        // A Workroom that waits for commands says which of the two a task is.
        let view = json!({"waiting": {"until": 1_800_000_000, "for": "commands", "at_work": [
            {"task": 5, "cuts": 2, "waited": false}, {"task": 6, "cuts": 0, "waited": true, "again": true},
            {"task": 7, "cuts": 0, "waited": true, "again": false}]}});
        let now = |id: i64| {
            show(
                &json!({"id": id, "standing": "working", "restart": of_restart(&view, id)}),
                "PAGE",
            )
        };
        assert!(
            now(5).contains(&format!(
                "at {until} at the latest. It waits for commands that run, not for turns"
            )) && now(5).contains("It was cut twice before."),
            "{}",
            now(5)
        );
        assert!(
            now(6).contains("for what this task runs now")
                && now(6).contains("goes on by itself after the restart")
                && !now(6).contains("before."),
            "{}",
            now(6)
        );
        // A workflow's command is not run again unless its step allows it, and is not said to go on.
        assert!(
            now(7).contains("for the workflow's command of this task")
                && now(7).contains("is not run again by itself")
                && !now(7).contains("goes on by itself"),
            "{}",
            now(7)
        );
        assert!(
            !said(7).contains("Restart:"),
            "a task with nothing that runs"
        );
        assert!(of_restart(&json!({"waiting": null}), 5).is_null());
    }

    #[test]
    fn a_task_is_shown_with_its_agent_its_check_its_errors_and_its_reply() {
        let said = show(
            &json!({"id": 5, "title": "Fix it", "project": "site", "standing": "check_failed", "runs_as_name": "Claude Code",
                "agent": "Reviewer", "model": "opus", "waiting": [],
                "check": {"state": "failed", "current": true, "command": "make test", "why": "", "output": "1 failed\n"},
                "errors": [{"text": "The turn failed: x"}], "last_reply": {"text": "Done.\nAll of it."}}),
            "PAGE",
        );
        for want in [
            "Task 5 (Fix it): its check did not pass.",
            "Reviewer (Claude Code), model opus",
            "Check failed: make test\n  | 1 failed",
            "The turn failed: x",
            "  Done.\n  All of it.",
        ] {
            assert!(said.contains(want), "{want:?} in {said}");
        }
    }
}
