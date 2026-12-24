//! `workroom service restart`, and `install` over a service that runs: the Workroom that runs is asked to restart
//! (`/api/restart`), so that running checks and other long commands come to their end first, and this command says
//! what it waits for until the new one answers. systemd is asked here only where that cannot be: the service does not run, it runs a
//! version that knows no such request, or `--now` was given and it does not do it.

use std::time::Duration;

use serde_json::{json, Value};

use crate::task_cli::client::{Client, Refused};

/// How often the Workroom that runs is asked what it waits for.
const ASK_EVERY: Duration = Duration::from_secs(2);
/// How long nothing may answer before the restart is taken for a failed one: a start first brings cut work back.
const COMES_BACK: u64 = 120;
/// How long one told to restart now may go on answering before systemd ends it.
const NOW_WAIT: u64 = 10;

/// What is asked of the Workroom that runs, and the time that passes between: a test stands in for both.
pub(super) trait Page {
    fn get(&self, path: &str) -> Result<Value, Refused>;
    fn post(&self, path: &str, body: &Value) -> Result<Value, Refused>;
    fn pause(&self, d: Duration);
    fn say(&self, line: &str);
}

impl Page for Client {
    fn get(&self, path: &str) -> Result<Value, Refused> {
        Client::get(self, path)
    }
    fn post(&self, path: &str, body: &Value) -> Result<Value, Refused> {
        Client::post(self, path, body)
    }
    fn pause(&self, d: Duration) {
        std::thread::sleep(d);
    }
    fn say(&self, line: &str) {
        println!("{line}");
    }
}

/// What is left to do once the Workroom that ran was asked.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Next {
    /// It has started again.
    Done,
    /// Nothing is left to wait for, or it is not to be waited for: systemd restarts the service.
    Systemd,
    /// The person called the restart off on the page.
    CalledOff,
}

/// How long to wait, as the command line says it: `--now`, `--wait MINUTES`, `--at-most MINUTES`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Wait {
    /// Not at all.
    pub now: bool,
    /// The most minutes it waits for running commands, in place of the setting.
    pub minutes: Option<u64>,
    /// No longer than this, whatever the setting says.
    pub at_most: Option<u64>,
}

/// Restart the Workroom that the service `name` runs: at once, or when the commands that run have ended, within the minutes of
/// `wait` (none: its own settings; `default` where it is too old to have them).
pub(super) fn ask(page: &dyn Page, name: &str, wait: Wait, default: u64) -> Result<Next, String> {
    let now = wait.now;
    let hint = |why: String| {
        format!(
            "{why}\n  Nothing was restarted, because what runs could not be waited for. To restart all the same, \
             which cuts it: workroom service restart{} --now",
            super::name_flag(name)
        )
    };
    // Looked for first with a GET: an older version's `POST /api/restart` restarts at once, whatever runs.
    let before = match page.get("/api/restart") {
        Ok(v) => v["run"].as_str().unwrap_or("").to_string(),
        Err(_) if now => return Ok(Next::Systemd),
        Err(Refused::Said(why)) => {
            return match running_turns(page) {
                Some(_) => {
                    let minutes = wait.minutes.unwrap_or(default);
                    let minutes = wait.at_most.map_or(minutes, |most| minutes.min(most));
                    Ok(wait_for_older(page, minutes))
                }
                None => Err(hint(format!("the Workroom that runs refused: {why}"))),
            }
        }
        Err(Refused::NoAnswer(why)) => return Err(hint(why)),
    };
    let mut body = json!({"service": name, "now": now});
    for (key, minutes) in [
        ("wait_minutes", wait.minutes),
        ("at_most_minutes", wait.at_most),
    ] {
        if let Some(m) = minutes {
            body[key] = json!(m);
        }
    }
    match page.post("/api/restart", &body) {
        Ok(_) => {}
        Err(_) if now => return Ok(Next::Systemd),
        Err(Refused::Said(why) | Refused::NoAnswer(why)) => return Err(hint(why)),
    }
    let mut said = String::new();
    // Whether what was said last of the time was said of its closing part.
    let mut closing_said = None;
    let mut silent = 0;
    let mut waited = 0;
    loop {
        match page.get("/api/restart") {
            Ok(v) if v["run"].as_str() != Some(before.as_str()) => return Ok(Next::Done),
            Ok(v) if v["waiting"].is_null() => {
                return match v["failed"].as_str().unwrap_or("") {
                    "" => Ok(Next::CalledOff),
                    why => Err(why.to_string()),
                }
            }
            Ok(_) if now && waited >= NOW_WAIT => return Ok(Next::Systemd),
            Ok(v) => {
                silent = 0;
                let waiting = &v["waiting"];
                let closing = closes(waiting);
                let line = waits_for(waiting);
                if !now && line != said && !line.is_empty() {
                    if closing_said != Some(closing) {
                        page.say(&at_the_latest(waiting));
                    }
                    if said.is_empty() {
                        page.say(&ways_out(name));
                    }
                    closing_said = Some(closing);
                    page.say(&line);
                    said = line;
                }
            }
            Err(_) if silent >= COMES_BACK => return Err(not_back(name)),
            Err(_) => silent += ASK_EVERY.as_secs(),
        }
        page.pause(ASK_EVERY);
        waited += ASK_EVERY.as_secs();
    }
}

/// Workroom went down and stays down: what to look at, and the way out when systemd has counted too many starts
/// (`StartLimitBurst` in the unit).
fn not_back(name: &str) -> String {
    let flag = super::name_flag(name);
    format!(
        "Workroom went down to restart and has not answered for {COMES_BACK} seconds\n  \
         To see how it is: workroom service status{flag}\n  \
         If it was restarted many times within a few minutes, the system has stopped starting it. These two commands \
         let it start again:\n    \
         systemctl --user reset-failed {name}.service\n    \
         workroom service start{flag}"
    )
}

fn running_turns(page: &dyn Page) -> Option<u64> {
    page.get("/api/health").ok()?["running_turns"].as_u64()
}

/// A Workroom from before it could wait by itself: a moment is waited for in which no turn runs. It goes on starting
/// turns, so there may be none; after `minutes` what runs is cut, as with a newer one.
fn wait_for_older(page: &dyn Page, minutes: u64) -> Next {
    let mut left = minutes * 60;
    let mut said = None;
    while let Some(n) = running_turns(page).filter(|n| *n > 0 && left > 0) {
        if said.is_none() {
            page.say(&format!(
                "The Workroom that runs is an older version, which cannot hold new turns back. It is restarted when no \
                 turn runs, in {} at the latest.",
                in_minutes(minutes * 60)
            ));
        }
        if said != Some(n) {
            page.say(&format!(
                "Waiting for {n} running turn{}",
                if n == 1 { "" } else { "s" }
            ));
            said = Some(n);
        }
        page.pause(ASK_EVERY);
        left = left.saturating_sub(ASK_EVERY.as_secs());
    }
    Next::Systemd
}

fn in_minutes(secs: u64) -> String {
    match secs.div_ceil(60) {
        1 => "1 minute".into(),
        n => format!("{n} minutes"),
    }
}

/// Whether no new turn starts any more. Only a version whose restart had two parts says that they still do: it waited
/// longer for a turn that had been cut before.
fn closes(waiting: &Value) -> bool {
    waiting["closing"] != false
}

/// Whether the Workroom that runs waits for commands and not for turns, as it says itself. An earlier version waited
/// for all that ran.
fn for_commands(waiting: &Value) -> bool {
    waiting["for"] == "commands"
}

/// Until when it waits at most, and what of new turns.
fn at_the_latest(waiting: &Value) -> String {
    let until = waiting["until"].as_i64().unwrap_or(0);
    let left = in_minutes((until - crate::clock::now()).max(0) as u64);
    // The time that was set, where it waits longer than that for a command that an earlier restart cut.
    let usual = waiting["usual"].as_i64().filter(|usual| *usual < until);
    let until = crate::engine::rest::when(until);
    // Its own time is up already, and it waits only for that command.
    if usual.is_some_and(|usual| usual <= crate::clock::now()) && for_commands(waiting) {
        return format!(
            "Workroom restarts as soon as a command that it waits longer for, since an earlier restart ended one \
             like it, has ended and what follows its end is done: in {left} at the latest ({until}). It does not \
             wait for turns: what still runs then is cut, and a turn goes on by itself after the restart. No new \
             turn and no new long command starts until then; only a command that a workflow runs still does."
        );
    }
    if let Some(usual) = usual.filter(|_| for_commands(waiting)) {
        let soon = in_minutes((usual - crate::clock::now()).max(0) as u64);
        let usual = crate::engine::rest::when(usual);
        return format!(
            "Workroom restarts once the checks and other long commands that run now have ended, in {soon} at the \
             latest ({usual}); only for a command like one that an earlier restart ended it waits longer, until \
             it has ended, {until} at the latest. It does not wait for turns: one that still runs then is cut, and goes on by \
             itself after the restart. No new turn and no new long command starts until then; only a command that a \
             workflow runs still does."
        );
    }
    if for_commands(waiting) {
        return format!(
            "Workroom restarts once the checks and other long commands that run now have ended, in {left} at the \
             latest ({until}). It does not wait for turns: one that still runs then is cut, and goes on by itself \
             after the restart. No new turn and no new long command starts until then; only a command that a \
             workflow runs still does."
        );
    }
    if closes(waiting) {
        return format!(
            "Workroom restarts once running work has ended, in {left} at the latest ({until}). No new turn starts \
             until then."
        );
    }
    format!(
        "A turn that an earlier restart already cut still runs, so Workroom waits longer for it: {left} at most, until \
         {until}. New turns start as usual until that turn has ended, or until {} at the latest.",
        crate::engine::rest::when(waiting["closes"].as_i64().unwrap_or(0))
    )
}

fn ways_out(name: &str) -> String {
    format!(
        "Ctrl+C leaves the restart planned; the page can call it off. To cut what runs: workroom service restart{} --now",
        super::name_flag(name)
    )
}

/// "The project's check" inside a sentence: "the project's check".
fn lower_first(words: &str) -> String {
    let mut rest = words.chars();
    rest.next().map_or_else(String::new, |first| {
        first.to_lowercase().chain(rest).collect()
    })
}

/// One item that a restart would cut something of, with what goes on in it.
fn item(w: &Value) -> String {
    let runs = w["runs"].as_str().unwrap_or("");
    let what = match w["what"].as_str() {
        _ if !runs.is_empty() => format!("{} runs", lower_first(runs)),
        Some("check") if w["waited"] == false => "its check stands in line".into(),
        Some("check") => "its check runs".into(),
        Some("workflow") => "its workflow runs".into(),
        _ if w["asks"] == true => "it waits for your answer on the page".into(),
        _ if w["waited"] == true => "Workroom is at work on it".into(),
        _ => "its agent works".into(),
    };
    // A command of a kind that an earlier restart cut for the task: this one waits for it past its usual time.
    let what = match w["waited"] == true && w["cut_before"] == true {
        true => {
            format!("{what}: an earlier restart ended one like it, so this one waits longer for it")
        }
        false => what,
    };
    let cut = match w["cuts"].as_i64().unwrap_or(0) {
        0 => String::new(),
        n => format!("; cut {} before", crate::engine::cuts::times(n)),
    };
    format!(
        "#{} {} ({what}{cut})",
        w["task"],
        w["title"].as_str().unwrap_or("")
    )
}

/// What a restart waits for, in one line; empty when for nothing. One that waits for commands also says which turns
/// it does not wait for. From an earlier version: all that runs, and before its closing part only the turns it waits
/// longer for.
fn waits_for(waiting: &Value) -> String {
    let work = || waiting["at_work"].as_array().into_iter().flatten();
    if for_commands(waiting) {
        let of = |waited: bool| -> Vec<String> {
            work()
                .filter(|w| (w["waited"] == true) == waited)
                .map(item)
                .collect()
        };
        let (waited, cut) = (of(true), of(false));
        if waited.is_empty() {
            return String::new();
        }
        let cut = match cut.len() {
            0 => String::new(),
            _ => format!(
                ". Not waited for, to go on after the restart: {}",
                cut.join(", ")
            ),
        };
        return format!("Waiting for {}{cut}", waited.join(", "));
    }
    let closing = closes(waiting);
    let items: Vec<String> = work()
        .filter(|w| closing || w["longer"] == true)
        .map(item)
        .collect();
    if items.is_empty() {
        return String::new();
    }
    format!("Waiting for {}", items.join(", "))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::collections::VecDeque;

    /// A Workroom that gives the answers it was set, in order, and keeps what it was asked.
    #[derive(Default)]
    struct Stub {
        answers: RefCell<VecDeque<Result<Value, Refused>>>,
        asked: RefCell<Vec<String>>,
        said: RefCell<Vec<String>>,
    }

    impl Stub {
        fn of(answers: Vec<Result<Value, Refused>>) -> Stub {
            Stub {
                answers: RefCell::new(answers.into()),
                ..Default::default()
            }
        }
        fn next(&self, asked: String) -> Result<Value, Refused> {
            self.asked.borrow_mut().push(asked);
            self.answers.borrow_mut().pop_front().unwrap_or(Err(gone()))
        }
    }

    impl Page for Stub {
        fn get(&self, path: &str) -> Result<Value, Refused> {
            self.next(format!("GET {path}"))
        }
        fn post(&self, path: &str, body: &Value) -> Result<Value, Refused> {
            self.next(format!("POST {path} {body}"))
        }
        fn pause(&self, _: Duration) {}
        fn say(&self, line: &str) {
            self.said.borrow_mut().push(line.to_string());
        }
    }

    fn minutes(n: u64) -> Wait {
        Wait {
            minutes: Some(n),
            ..Wait::default()
        }
    }
    fn at_once() -> Wait {
        Wait {
            now: true,
            ..Wait::default()
        }
    }
    fn gone() -> Refused {
        Refused::NoAnswer("no Workroom answers".into())
    }
    fn waiting(work: Value) -> Result<Value, Refused> {
        Ok(
            json!({"run": "a", "waiting": {"until": crate::clock::now() + 600, "at_work": work}, "failed": ""}),
        )
    }
    fn idle(run: &str, failed: &str) -> Result<Value, Refused> {
        Ok(json!({"run": run, "waiting": null, "failed": failed}))
    }

    #[test]
    fn it_waits_says_for_what_once_and_ends_when_the_new_one_answers() {
        let work = || waiting(json!([{"task": 7, "title": "Slow", "what": "turn", "asks": false}]));
        let page = Stub::of(vec![
            idle("a", ""),
            Ok(json!({})),
            work(),
            work(),
            Err(gone()),
            idle("b", ""),
        ]);
        assert_eq!(ask(&page, "workroom", minutes(20), 15), Ok(Next::Done));
        let asked = page.asked.borrow();
        assert_eq!(asked[0], "GET /api/restart");
        let body: Value =
            serde_json::from_str(asked[1].strip_prefix("POST /api/restart ").unwrap()).unwrap();
        assert_eq!(
            body,
            json!({"service": "workroom", "now": false, "wait_minutes": 20})
        );
        let said = page.said.borrow();
        assert_eq!(said.len(), 3, "{said:?}");
        assert!(said[0].contains("in 10 minutes at the latest"), "{said:?}");
        assert!(said[1].contains("workroom service restart --now"));
        assert_eq!(said[2], "Waiting for #7 Slow (its agent works)");
    }

    #[test]
    fn a_turn_cut_before_is_named_with_the_time_it_is_waited_for() {
        let until = crate::clock::now() + 3600;
        let work = json!([
            {"task": 7, "title": "Slow", "what": "turn", "asks": false, "cuts": 2, "longer": true},
            {"task": 8, "title": "New", "what": "turn", "asks": false, "cuts": 0, "longer": false},
        ]);
        let part = |closing: bool| {
            Ok(
                json!({"run": "a", "failed": "", "waiting": {"until": until, "closes": until - 900,
                    "closing": closing, "at_work": work}}),
            )
        };
        let page = Stub::of(vec![
            idle("a", ""),
            Ok(json!({})),
            part(false),
            part(false),
            part(true),
            idle("b", ""),
        ]);
        let wait = Wait {
            at_most: Some(60),
            ..Wait::default()
        };
        assert_eq!(ask(&page, "workroom", wait, 15), Ok(Next::Done));
        assert!(page.asked.borrow()[1].contains("\"at_most_minutes\":60"));
        let said = page.said.borrow();
        let (until, closes) = (
            crate::engine::rest::when(until),
            crate::engine::rest::when(until - 900),
        );
        assert_eq!(said.len(), 5, "{said:?}");
        assert!(
            said[0].contains(&format!("60 minutes at most, until {until}."))
                && said[0].contains(&format!("or until {closes} at the latest")),
            "{said:?}"
        );
        assert_eq!(
            said[2],
            "Waiting for #7 Slow (its agent works; cut twice before)"
        );
        assert!(said[3].contains("No new turn starts until then"));
        assert_eq!(
            said[4],
            "Waiting for #7 Slow (its agent works; cut twice before), #8 New (its agent works)"
        );
    }

    #[test]
    fn one_that_waits_for_commands_says_which_and_which_turns_it_does_not_wait_for() {
        let until = crate::clock::now() + 600;
        let work = json!([
            {"task": 7, "title": "Slow", "what": "turn", "asks": false, "cuts": 0, "runs": "The agent's check", "waited": true},
            {"task": 8, "title": "New", "what": "turn", "asks": false, "cuts": 2, "runs": "", "waited": false},
            {"task": 9, "title": "Next", "what": "check", "asks": false, "cuts": 0, "runs": "", "waited": false},
        ]);
        let part = |work: &Value| {
            Ok(
                json!({"run": "a", "failed": "", "waiting": {"until": until, "for": "commands", "at_work": work}}),
            )
        };
        let page = Stub::of(vec![
            idle("a", ""),
            Ok(json!({})),
            part(&work),
            part(&work),
            idle("b", ""),
        ]);
        assert_eq!(ask(&page, "workroom", Wait::default(), 10), Ok(Next::Done));
        let said = page.said.borrow();
        assert_eq!(said.len(), 3, "{said:?}");
        assert!(
            said[0].contains("once the checks and other long commands that run now have ended, in 10 minutes at the latest")
                && said[0].contains("It does not wait for turns"),
            "{said:?}"
        );
        assert_eq!(
            said[2],
            "Waiting for #7 Slow (the agent's check runs). Not waited for, to go on after the restart: \
             #8 New (its agent works; cut twice before), #9 Next (its check stands in line)"
        );
        // A command of a kind that an earlier restart cut for its task is said to be waited for longer: where it is
        // waited for at all.
        let before = |waited: bool| {
            json!({"task": 7, "title": "Slow", "what": "turn", "asks": false, "cuts": 1, "runs": "The agent's check",
                "waited": waited, "cut_before": true})
        };
        assert_eq!(
            item(&before(true)),
            "#7 Slow (the agent's check runs: an earlier restart ended one like it, so this one waits longer for it; cut once before)"
        );
        assert_eq!(
            item(&before(false)),
            "#7 Slow (the agent's check runs; cut once before)"
        );
        // Where it waits longer than its time for such a command, both times are said; and once its own time is
        // up, only the one that is left.
        let now = crate::clock::now();
        let longer = |usual: i64| {
            at_the_latest(&json!({"until": now + 1800, "usual": usual, "for": "commands"}))
        };
        assert!(
            longer(now + 600).contains("in 10 minutes at the latest")
                && longer(now + 600).contains(
                    "only for a command like one that an earlier restart ended it waits longer"
                )
                && longer(now + 600).contains("at the latest. It does not wait for turns"),
            "{}",
            longer(now + 600)
        );
        assert!(
            longer(now - 5).starts_with(
                "Workroom restarts as soon as a command that it waits longer for, since an earlier restart \
                 ended one like it, has ended"
            ) && longer(now - 5).contains("in 30 minutes at the latest")
                && !longer(now - 5).contains("in 0 minutes"),
            "{}",
            longer(now - 5)
        );
        assert!(!longer(now + 1800).contains("earlier restart"));
        // With nothing to wait for it says nothing of what it cuts: it restarts at once.
        let turns = json!([{"task": 8, "title": "New", "what": "turn", "waited": false}]);
        assert_eq!(waits_for(&part(&turns).unwrap()["waiting"]), "");
    }

    #[test]
    fn a_restart_called_off_or_not_possible_ends_the_wait() {
        let page = Stub::of(vec![idle("a", ""), Ok(json!({})), idle("a", "")]);
        assert_eq!(
            ask(&page, "workroom", Wait::default(), 15),
            Ok(Next::CalledOff)
        );
        let page = Stub::of(vec![
            idle("a", ""),
            Ok(json!({})),
            idle("a", "Not restarted: bad file"),
        ]);
        assert_eq!(
            ask(&page, "workroom", Wait::default(), 15),
            Err("Not restarted: bad file".into())
        );
    }

    #[test]
    fn an_older_version_is_never_sent_the_request_that_would_restart_it_at_once() {
        let old = || Err(Refused::Said("no such address".into()));
        let turns = |n: u64| Ok(json!({"running_turns": n}));
        let page = Stub::of(vec![old(), turns(2), turns(2), turns(1), turns(0)]);
        assert_eq!(
            ask(&page, "workroom", Wait::default(), 15),
            Ok(Next::Systemd)
        );
        assert!(!page.asked.borrow().iter().any(|a| a.starts_with("POST")));
        assert_eq!(page.said.borrow().len(), 3, "{:?}", page.said.borrow());
        // Its time is up while a turn still runs.
        let mut answers = vec![old()];
        answers.extend((0..40).map(|_| turns(1)));
        let page = Stub::of(answers);
        assert_eq!(ask(&page, "workroom", minutes(1), 15), Ok(Next::Systemd));
        assert_eq!(page.asked.borrow().len(), 1 + 1 + 31);
    }

    #[test]
    fn one_that_cannot_be_asked_is_left_running_unless_now_is_said() {
        let why = ask(&Stub::of(vec![]), "wr2", Wait::default(), 15).unwrap_err();
        assert!(
            why.contains("workroom service restart --name wr2 --now"),
            "{why}"
        );
        assert_eq!(
            ask(&Stub::of(vec![]), "wr2", at_once(), 15),
            Ok(Next::Systemd)
        );
        // Told to restart now, it goes on as if nothing had been said: systemd ends it.
        let mut answers = vec![idle("a", ""), Ok(json!({}))];
        answers.extend((0..20).map(|_| waiting(json!([]))));
        assert_eq!(
            ask(&Stub::of(answers), "workroom", at_once(), 15),
            Ok(Next::Systemd)
        );
        // One that went down and stays down is said, not waited for without end, with what to do next for that service.
        for (name, flag) in [("workroom", ""), ("wr2", " --name wr2")] {
            let page = Stub::of(vec![idle("a", ""), Ok(json!({}))]);
            let why = ask(&page, name, Wait::default(), 15).unwrap_err();
            assert!(why.contains("has not answered"), "{why}");
            assert!(why.contains("the system has stopped starting it"), "{why}");
            let lines: Vec<&str> = why.lines().map(str::trim).collect();
            let look = format!("To see how it is: workroom service status{flag}");
            assert!(lines.contains(&look.as_str()), "{why}");
            assert_eq!(
                lines[lines.len() - 2..],
                [
                    format!("systemctl --user reset-failed {name}.service"),
                    format!("workroom service start{flag}"),
                ],
                "{why}"
            );
        }
    }
}
