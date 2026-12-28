//! `workroom task keep`: the choice between two versions of a file that an update of a task waits for, and how `show` and
//! `wait` tell of it. What happened to a file and whose each version is, is Workroom's to say (`engine/versions.rs`).

use serde_json::{json, Map, Value};

use super::client::{Client, Refused};
use super::said::{line, plain, quoted, text};
use super::words::Given;
use super::{post_in_line, print_done, status, Done, Fault};

const WORDS: [&str; 3] = ["mine", "agent", "both"];

fn view(client: &Client, id: i64) -> Result<Value, Refused> {
    client.get(&format!("/api/tasks/{id}/versions"))
}

/// The status with the files that wait for the choice, where it says that one waits.
pub fn with_versions(client: &Client, mut status: Value) -> Value {
    if status["choice_waits"] == true {
        status["versions"] = view(client, status["id"].as_i64().unwrap_or(0)).unwrap_or_default();
    }
    status
}

fn files(view: &Value) -> &[Value] {
    view["versions"].as_array().map_or(&[], Vec::as_slice)
}

fn listed(names: &Value) -> String {
    let names = names.as_array().into_iter().flatten();
    let names: Vec<String> = names.filter_map(|n| n.as_str().map(plain)).collect();
    names.join(", ")
}

/// What `word` keeps of the file `v`: whose side that is, what becomes of the file, and what is then in no file.
fn keeps(v: &Value, word: &str) -> String {
    // Whose a side is, and the same at the start of a sentence: before a noun, and alone.
    let project = match v["you"] == true {
        true => ("your", "Your", "Yours"),
        false => ("the project's", "The project's", "The project's"),
    };
    let task = ("this task's", "This task's", "This task's");
    let (this, removed, other) = match word {
        "agent" => (task.0, &v["ours"]["removed"], project),
        _ => (project.0, &v["theirs"]["removed"], task),
    };
    let went = listed(&v["went"]);
    if word == "both" {
        let (file, second) = (plain(text(v, "file")), plain(text(v, "second")));
        return format!("{this} version as {file}, and this task's beside it as {second}");
    }
    match (v["second"].is_string(), removed == true, went.as_str()) {
        (true, _, "") => format!("{this} version. {} is then in no file", other.2),
        // Which side's text went there is not told: the line above says where it is.
        (true, _, _) => format!("{this} version"),
        (_, true, "") => format!("{this} side: the file stays removed. {} change is then in no file", other.1),
        (_, true, _) => format!("{this} side: the file stays removed. Its text is now in {went}, without {} change", other.0),
        (_, _, "") => format!("{this} side: the file is back, with the change in it"),
        _ => format!("{this} side: the file is back, with the change in it. Its text is then there twice, here and in {went}"),
    }
}

/// The word that loses nothing, as the page has it chosen at first.
fn safe_word(v: &Value) -> &'static str {
    match (v["second"].is_string(), v["theirs"]["removed"] == true) {
        (true, _) => "both",
        (_, true) => "agent",
        _ => "mine",
    }
}

/// The files that wait, each with what can be kept of it, and the commands that go on.
pub fn waiting(status: &Value) -> String {
    let (id, view) = (&status["id"], &status["versions"]);
    let all = files(view);
    if all.is_empty() {
        return String::new();
    }
    let mut out = String::from("Its update waits for you to choose which version to keep:\n");
    for v in all {
        let (file, says) = (plain(text(v, "file")), plain(text(v, "says")));
        out.push_str(&format!("  {file}\n    {says}."));
        let (went, came) = (listed(&v["went"]), listed(&v["came"]));
        out.push_str(&match (&v["theirs"]["removed"], &v["ours"]["removed"]) {
            (Value::Bool(true), _) => " This task changed it.".to_string(),
            (_, Value::Bool(true)) => " This task removed it.".to_string(),
            _ if went.is_empty() => String::new(),
            _ => format!(" Part of its text is now in {went}."),
        });
        if !came.is_empty() {
            out.push_str(&format!(" New since then: {came}. Workroom can't look into this file to see whether it is in one of them."));
        }
        out.push('\n');
        // `both` only where there is a second version to keep beside the first.
        for word in &WORDS[..if v["second"].is_string() { 3 } else { 2 }] {
            out.push_str(&format!("    {word:<5}  {}.\n", keeps(v, word)));
        }
    }
    out.push_str("  A changed version that is not kept can still be had from the task's conversation on the page.\n");
    let went = all.iter().any(|v| v["went"].is_array());
    if view["agent"] == true && went {
        out.push_str(&format!(
            "  First, have its agent bring the change over: workroom task update {id}\n"
        ));
    }
    let keep = if let [one] = all {
        safe_word(one).to_string()
    } else {
        let each = |v| quoted(&format!("{}={}", plain(text(v, "file")), safe_word(v)));
        let each = all.iter().map(each).collect::<Vec<_>>().join(" ");
        // After `--` a name that starts with a dash is no option.
        format!("-- {each}   (or one word for all)")
    };
    out.push_str(&format!(
        "  Keep, for example: workroom task keep {id} {keep}\n"
    ));
    if view["agent"] == true && !went {
        out.push_str(&format!(
            "  Or let its agent combine them: workroom task update {id}\n"
        ));
    }
    out
}

/// The choice for each file that waits, from the words given: one for all, or FILE=WORD for each.
fn choices(view: &Value, given: &[String]) -> Result<Map<String, Value>, String> {
    let names: Vec<&str> = files(view).iter().map(|v| text(v, "file")).collect();
    let mut out = Map::new();
    let mut wrong = None;
    for one in given {
        // The last one: a file's name may have a "=" in it.
        match one.rsplit_once('=') {
            None if given.len() == 1 && WORDS.contains(&one.as_str()) => {
                out.extend(names.iter().map(|n| (n.to_string(), json!(one))));
            }
            Some((file, _)) if !names.contains(&file) => {
                wrong = Some(format!("{file:?} does not wait for a choice"));
            }
            Some((file, word)) if WORDS.contains(&word) && !out.contains_key(file) => {
                out.insert(file.into(), json!(word));
            }
            _ => wrong = Some(format!("{one:?} is neither one word for all files nor FILE=WORD, once for a file, with mine, agent or both")),
        }
    }
    let left = names.iter().find(|n| !out.contains_key(**n));
    match wrong.or(left.map(|n| format!("{n:?} has no word yet: mine, agent or both"))) {
        None => Ok(out),
        Some(why) => Err(format!(
            "{why}. Nothing was sent. The files that wait:\n  {}",
            names
                .iter()
                .map(|n| plain(n))
                .collect::<Vec<_>>()
                .join("\n  ")
        )),
    }
}

/// What came of the choice, from Workroom's answer: the lines of the conversation from the first about one of `files` on.
fn came_of(said: &Value, files: &Map<String, Value>) -> Vec<Value> {
    let events = said["events"].as_array().map_or(&[][..], Vec::as_slice);
    let last_of = |f: &String| events.iter().rposition(|e| e["data"]["kept_version"] == *f);
    let first = files.keys().filter_map(last_of).min();
    events[first.unwrap_or(events.len())..]
        .iter()
        .filter(|e| e["kind"] == "note" && e["data"]["text"].is_string())
        .map(|e| json!({"file": e["data"]["kept_version"], "text": e["data"]["text"]}))
        .collect()
}

pub fn keep(client: &Client, given: &Given) -> Done {
    let id = given.task().map_err(Fault::Wrong)?;
    if given.words.len() < 2 {
        return Err(Fault::Wrong(format!(
            "say which version to keep: mine, agent or both. `workroom task show {id}` says what each keeps"
        )));
    }
    let view = view(client, id)?;
    // Where nothing waits, Workroom says so itself: it refuses a choice that names no file.
    let choices = match files(&view) {
        [] => Map::new(),
        _ => choices(&view, &given.words[1..]).map_err(Fault::Wrong)?,
    };
    let said = post_in_line(
        client,
        given,
        id,
        "versions",
        &json!({ "choices": choices }),
    )?;
    let kept = came_of(&said, &choices);
    let mut did = format!("Your choice for task {id} is kept.\n");
    for note in &kept {
        did.push_str(&format!("  {}\n", plain(text(note, "text"))));
    }
    let kept = json!({ "kept": kept });
    print_done(given, id, status(client, id), kept, &did, |status| {
        did.clone() + &line(status)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(name: &str, removed: [bool; 2], second: Option<&str>) -> Value {
        json!({"file": name, "says": "SAYS", "second": second, "went": null, "came": [],
            "theirs": {"who": "Mine", "removed": removed[0]}, "ours": {"who": "The agent's", "removed": removed[1]}})
    }

    fn told(all: &[&Value], agent: bool) -> String {
        waiting(&json!({"id": 5, "versions": {"versions": all, "agent": agent}}))
    }

    #[test]
    fn each_file_says_what_each_word_keeps_and_what_is_lost() {
        let both = file("a.txt", [false, false], Some("a (agent's version).txt"));
        assert_eq!(
            told(&[&both], true),
            "Its update waits for you to choose which version to keep:\n  a.txt\n    SAYS.\n\
             \x20   mine   the project's version. This task's is then in no file.\n\
             \x20   agent  this task's version. The project's is then in no file.\n\
             \x20   both   the project's version as a.txt, and this task's beside it as a (agent's version).txt.\n\
             \x20 A changed version that is not kept can still be had from the task's conversation on the page.\n\
             \x20 Keep, for example: workroom task keep 5 both\n\
             \x20 Or let its agent combine them: workroom task update 5\n"
        );
        let mut gone = file("-it's.txt", [true, false], None);
        let got = told(&[&gone], false);
        for said in [
            "    SAYS. This task changed it.\n    mine   the project's side: the file stays removed. This task's change is then in no file.\n",
            "    agent  this task's side: the file is back, with the change in it.\n  A changed",
            "page.\n  Keep, for example: workroom task keep 5 agent\n",
        ] {
            assert!(got.contains(said), "{said}: {got}");
        }
        let got = told(&[&file("d", [false, true], None)], false);
        assert!(got.contains(" This task removed it.\n") && got.contains("keep 5 mine\n"));
        gone["went"] = json!(["x.txt", "y.txt"]);
        let got = told(&[&both, &gone], true);
        for said in [
            "    mine   the project's side: the file stays removed. Its text is now in x.txt, y.txt, without this task's change.\n",
            "    agent  this task's side: the file is back, with the change in it. Its text is then there twice, here and in x.txt, y.txt.\n",
        ] {
            assert!(got.contains(said), "{said}: {got}");
        }
        assert!(got.ends_with(
            "  First, have its agent bring the change over: workroom task update 5\n  Keep, for example: \
             workroom task keep 5 -- 'a.txt=both' '-it'\\''s.txt=agent'   (or one word for all)\n"
        ), "{got}");
    }

    #[test]
    fn the_persons_own_side_is_called_theirs() {
        let mut both = file("a", [false, false], Some("b"));
        let mut gone = file("a", [false, true], None);
        (both["you"], gone["you"]) = (json!(true), json!(true));
        for (v, said) in [
            (&both, "\n    mine   your version. This task's is then in no file.\n    agent  this task's version. Yours is then in no file.\n    both   your version as a, and this task's beside it as b.\n"),
            (&gone, "\n    mine   your side: the file is back, with the change in it.\n    agent  this task's side: the file stays removed. Your change is then in no file.\n"),
        ] {
            assert!(told(&[v], false).contains(said), "{said}");
        }
        // Part of its text is in another file: nothing is said to be in none.
        both["went"] = json!(["c"]);
        assert_eq!(keeps(&both, "mine"), "your version");
        assert_eq!(keeps(&both, "agent"), "this task's version");
    }

    #[test]
    fn a_choice_that_does_not_fit_is_refused_with_the_files_that_wait() {
        let of = |name| file(name, [false, false], Some("s"));
        let view = json!({"versions": [of("a = b.txt"), of("-c.txt")]});
        let got = |given: &[&str]| {
            let given: Vec<String> = given.iter().map(|g| g.to_string()).collect();
            choices(&view, &given).map(Value::from)
        };
        let each = json!({"a = b.txt": "mine", "-c.txt": "both"});
        assert_eq!(got(&["a = b.txt=mine", "-c.txt=both"]), Ok(each));
        let all = json!({"a = b.txt": "agent", "-c.txt": "agent"});
        assert_eq!(got(&["agent"]), Ok(all));
        for (given, why) in [
            (&["theirs"][..], "\"theirs\" is neither"),
            (&["mine", "agent"][..], "\"agent\" is neither"),
            (&["-c.txt=mine"][..], "\"a = b.txt\" has no word yet"),
            (&["other=mine"][..], "\"other\" does not wait"),
            (&["-c.txt=his"][..], "\"-c.txt=his\" is neither"),
            (&["-c.txt=mine", "-c.txt=both"][..], "\"-c.txt=both\" is"),
        ] {
            let said = got(given).unwrap_err();
            assert!(said.starts_with(why), "{given:?}: {said}");
            assert!(said.ends_with("The files that wait:\n  a = b.txt\n  -c.txt"));
        }
    }
}
