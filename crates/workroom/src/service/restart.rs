//! `workroom service restart`, and `install` over a service that runs: the Workroom that runs is asked to restart
//! (`/api/restart`), so that running turns and checks come to their end first, and this command says what it waits
//! for until the new one answers. systemd is asked here only where that cannot be: the service does not run, it runs a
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

/// Restart the Workroom that the service `name` runs: at once with `now`, else when running work has ended, `minutes`
/// at most (none: its own setting; `default` where it is too old to have one).
pub(super) fn ask(
    page: &dyn Page,
    name: &str,
    now: bool,
    minutes: Option<u64>,
    default: u64,
) -> Result<Next, String> {
    let hint = |why: String| {
        format!(
            "{why}\n  Nothing was restarted, because running agents could not be waited for. To restart all the same, \
             which cuts them: workroom service restart{} --now",
            super::name_flag(name)
        )
    };
    // Looked for first with a GET: an older version's `POST /api/restart` restarts at once, whatever runs.
    let before = match page.get("/api/restart") {
        Ok(v) => v["run"].as_str().unwrap_or("").to_string(),
        Err(_) if now => return Ok(Next::Systemd),
        Err(Refused::Said(why)) => {
            return match running_turns(page) {
                Some(_) => Ok(wait_for_older(page, minutes.unwrap_or(default))),
                None => Err(hint(format!("the Workroom that runs refused: {why}"))),
            }
        }
        Err(Refused::NoAnswer(why)) => return Err(hint(why)),
    };
    let mut body = json!({"service": name, "now": now});
    if let Some(m) = minutes {
        body["wait_minutes"] = json!(m);
    }
    match page.post("/api/restart", &body) {
        Ok(_) => {}
        Err(_) if now => return Ok(Next::Systemd),
        Err(Refused::Said(why) | Refused::NoAnswer(why)) => return Err(hint(why)),
    }
    let mut said = String::new();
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
                let line = waits_for(&v["waiting"]["at_work"]);
                if !now && line != said && !line.is_empty() {
                    if said.is_empty() {
                        page.say(&at_the_latest(&v["waiting"], name));
                    }
                    page.say(&line);
                    said = line;
                }
            }
            Err(_) if silent >= COMES_BACK => {
                return Err(format!(
                    "Workroom went down to restart and has not answered for {COMES_BACK} seconds"
                ))
            }
            Err(_) => silent += ASK_EVERY.as_secs(),
        }
        page.pause(ASK_EVERY);
        waited += ASK_EVERY.as_secs();
    }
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

fn at_the_latest(waiting: &Value, name: &str) -> String {
    let left = waiting["until"].as_i64().unwrap_or(0) - crate::clock::now();
    format!(
        "Workroom restarts once running work has ended, in {} at the latest. No new turn starts until then.\n\
         Ctrl+C leaves the restart planned; the page can call it off. To cut what runs: workroom service restart{} --now",
        in_minutes(left.max(0) as u64),
        super::name_flag(name)
    )
}

/// What a restart waits for, in one line; empty when for nothing.
fn waits_for(work: &Value) -> String {
    let items: Vec<String> = work
        .as_array()
        .into_iter()
        .flatten()
        .map(|w| {
            let what = match w["what"].as_str() {
                Some("check") => "its check runs",
                Some("workflow") => "its workflow runs",
                _ if w["asks"] == true => "it waits for your answer on the page",
                _ => "its agent works",
            };
            format!(
                "#{} {} ({what})",
                w["task"],
                w["title"].as_str().unwrap_or("")
            )
        })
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
        assert_eq!(ask(&page, "workroom", false, Some(20), 15), Ok(Next::Done));
        let asked = page.asked.borrow();
        assert_eq!(asked[0], "GET /api/restart");
        let body: Value =
            serde_json::from_str(asked[1].strip_prefix("POST /api/restart ").unwrap()).unwrap();
        assert_eq!(
            body,
            json!({"service": "workroom", "now": false, "wait_minutes": 20})
        );
        let said = page.said.borrow();
        assert_eq!(said.len(), 2, "{said:?}");
        assert!(said[0].contains("in 10 minutes at the latest"), "{said:?}");
        assert_eq!(said[1], "Waiting for #7 Slow (its agent works)");
    }

    #[test]
    fn a_restart_called_off_or_not_possible_ends_the_wait() {
        let page = Stub::of(vec![idle("a", ""), Ok(json!({})), idle("a", "")]);
        assert_eq!(ask(&page, "workroom", false, None, 15), Ok(Next::CalledOff));
        let page = Stub::of(vec![
            idle("a", ""),
            Ok(json!({})),
            idle("a", "Not restarted: bad file"),
        ]);
        assert_eq!(
            ask(&page, "workroom", false, None, 15),
            Err("Not restarted: bad file".into())
        );
    }

    #[test]
    fn an_older_version_is_never_sent_the_request_that_would_restart_it_at_once() {
        let old = || Err(Refused::Said("no such address".into()));
        let turns = |n: u64| Ok(json!({"running_turns": n}));
        let page = Stub::of(vec![old(), turns(2), turns(2), turns(1), turns(0)]);
        assert_eq!(ask(&page, "workroom", false, None, 15), Ok(Next::Systemd));
        assert!(!page.asked.borrow().iter().any(|a| a.starts_with("POST")));
        assert_eq!(page.said.borrow().len(), 3, "{:?}", page.said.borrow());
        // Its time is up while a turn still runs.
        let mut answers = vec![old()];
        answers.extend((0..40).map(|_| turns(1)));
        let page = Stub::of(answers);
        assert_eq!(
            ask(&page, "workroom", false, Some(1), 15),
            Ok(Next::Systemd)
        );
        assert_eq!(page.asked.borrow().len(), 1 + 1 + 31);
    }

    #[test]
    fn one_that_cannot_be_asked_is_left_running_unless_now_is_said() {
        let why = ask(&Stub::of(vec![]), "wr2", false, None, 15).unwrap_err();
        assert!(
            why.contains("workroom service restart --name wr2 --now"),
            "{why}"
        );
        assert_eq!(
            ask(&Stub::of(vec![]), "wr2", true, None, 15),
            Ok(Next::Systemd)
        );
        // Told to restart now, it goes on as if nothing had been said: systemd ends it.
        let mut answers = vec![idle("a", ""), Ok(json!({}))];
        answers.extend((0..20).map(|_| waiting(json!([]))));
        assert_eq!(
            ask(&Stub::of(answers), "workroom", true, None, 15),
            Ok(Next::Systemd)
        );
        // One that went down and stays down is said, not waited for without end.
        let page = Stub::of(vec![idle("a", ""), Ok(json!({}))]);
        assert!(ask(&page, "workroom", false, None, 15)
            .unwrap_err()
            .contains("has not answered"));
    }
}
