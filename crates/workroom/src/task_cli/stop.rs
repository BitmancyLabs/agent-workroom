//! `workroom task stop`: the page's Stop. What was stopped is in Workroom's answer (`engine/tasks.rs`, `stopped`): two
//! looks at the task, before and after, would call a turn stopped that had ended by itself between them.

use serde_json::{json, Value};

use super::client::{Client, Refused};
use super::said::{line, text};
use super::words::Given;
use super::{only_task, print_done, status, Done, Fault};
use crate::engine::stopped as key;

/// What a Stop did to task `id`, by the key Workroom answered with.
pub fn sentence(what: &str, id: i64) -> String {
    match what {
        key::TURN => "Asked the turn that runs to stop. What its agent changed until then is kept with the task.".into(),
        key::TURN_KEEPS_NOTHING => "Asked the turn that runs to stop.".into(),
        key::STARTING => "Asked the turn that was starting to stop. Its agent's program is not started.".into(),
        key::COMMAND => "Asked the command of its workflow that runs to stop.".into(),
        key::COMMAND_WAIT => {
            // Not that it did not run: one that a restart cut waits for its place anew.
            "Stopped the wait for a place for its workflow's command. It does not start by itself.".into()
        }
        key::MADE_FILES => {
            "Asked the command that writes the project's made files again to stop.".into()
        }
        key::TURN_LINE => "Took its turn out of the line: it does not start by itself. A message that no turn had begun on is kept with the task and is not sent. If a turn that was cut waited there, it does not go on either: send its message again if you still want it.".into(),
        key::CHECK_WAIT => format!("Stopped its wait for the project's check. If the check runs, it goes on to its end. To stop it too: workroom task check {id} --stop"),
        key::QUICK_CHECK_WAIT => {
            "Stopped its wait for the project's quick check. If that check runs, it goes on to its end.".into()
        }
        key::CUT_TURN => "The turn that was cut when Workroom stopped does not go on by itself. What there is of its work is still being brought back.".into(),
        key::FINISH_LINE => format!("Took its finished work out of the line: it is not in the project. To put it in the line again: workroom task finish {id}"),
        key::FINISH_UNREAD => "Took its work, which was being combined with newer work, out of the line: nothing of it went into the project.".into(),
        key::FINISH_NOT_KNOWN => format!("Took its finished work out of the line. It is not known whether the work is in the project already: look there first. Only if it is not there, finish it again: workroom task finish {id}"),
        // A newer Workroom may stop what this command does not know.
        _ => "Stopped it.".into(),
    }
}

/// The sentences of an answer, each on its line. An older Workroom does not say what it stopped.
pub fn sentences(stopped: &Value, id: i64) -> String {
    let keys = stopped.as_array().map_or(&[][..], Vec::as_slice);
    let said = |key: &Value| sentence(key.as_str().unwrap_or(""), id) + "\n";
    match keys {
        [] => said(&Value::Null),
        keys => keys.iter().map(said).collect(),
    }
}

pub fn stop(client: &Client, given: &Given) -> Done {
    let id = only_task(given)?;
    let answer = match client.post(&format!("/api/tasks/{id}/stop"), &json!({})) {
        Ok(answer) => answer,
        Err(Refused::Said(mut why)) => {
            if status(client, id).is_ok_and(|s| s["check"]["state"] == "running") {
                why.push_str(&format!("\nThe project's check of it runs or waits for room. To stop that: workroom task check {id} --stop"));
            }
            return Err(Fault::Failed(why));
        }
        Err(refused) => return Err(refused.into()),
    };
    let did = sentences(&answer["stopped"], id);
    let stopped = json!({ "stopped": answer["stopped"] });
    print_done(given, id, status(client, id), stopped, &did, |status| {
        // A turn that was asked to stop may still be ending.
        let way = match text(status, "standing") {
            "working" => format!("See how it ends: workroom task wait {id}"),
            _ => format!("See where it stands: workroom task show {id}"),
        };
        format!("{did}{}  {way}\n", line(status))
    })
}
