//! A step's limit on tries (`max_visits`): the round it counts in, and what the person is told when it is reached.
//!
//! An item's `visits` are how often it came into each step in its whole life, and are never set back. The limit
//! counts only the visits since the person last decided how the item goes on: `round` in the item's `flow` holds the
//! visits as they were just before that decision. An item with no `round` (none was decided yet, or it is from before
//! rounds were kept) has every visit counted.
//!
//! Only the person's own acts begin a round: an outcome they choose, a move by hand (running the step again is one),
//! a message that reopens a merged or discarded item, and one in a step whose `comment` list moves the item. Any other
//! comment does not: it is words for an agent and leaves the item where it is.
//! Nothing the workflow, a schedule or an agent does begins one, so a loop cannot give itself more tries. One exception
//! has a limit of its own: the project's coordinator sends a task it started back from its last step (`by_lead.rs`).

use super::*;

/// How much of what a checker or a command wrote is quoted where the person decides. All of it is in the conversation.
const MAX_QUOTED: usize = 400;

impl Flow {
    /// The same, with a new round begun: `before` is the item's visits as they are before the person's act counts. A move
    /// that waited for room is not made any more: the person has decided otherwise.
    pub(in crate::engine) fn fresh_round(mut self, before: &Value) -> Flow {
        self.0["round"] = before.clone();
        no_room_wait(&mut self.0);
        self
    }

    /// The same, with the item's next coming into `step` not counted as a try of it.
    pub(super) fn no_try(mut self, step: &str) -> Flow {
        if !self.0["round"].is_object() {
            self.0["round"] = json!({});
        }
        let before = self.0["round"][step].as_i64().unwrap_or(0);
        self.0["round"][step] = json!(before + 1);
        self
    }

    /// How often the item came into the step in this round.
    pub(super) fn tries(&self, visits: &Value, step: &str) -> i64 {
        let of = |v: &Value| v[step].as_i64().unwrap_or(0);
        (of(visits) - of(&self.0["round"])).max(0)
    }
}

/// What the item's limit says, in plain words: `limit` which step it came back to and how many tries that had, and
/// `wrong` what went wrong the last time, when that is known.
pub(super) struct Capped {
    pub limit: String,
    pub wrong: String,
}

impl Capped {
    pub fn whole(&self) -> String {
        format!("{} {}", self.limit, self.wrong)
            .trim_end()
            .to_string()
    }
}

/// `tries` in this round, `all` in the item's whole life.
fn limit_said(step: &str, tries: i64, all: i64) -> String {
    let since = if all > tries {
        format!(" since you last decided ({all} in all)")
    } else {
        String::new()
    };
    if tries == 1 {
        format!("The step “{step}” has had 1 try{since}, the most it may have before you decide.")
    } else {
        format!("It kept coming back to the step “{step}”, which has had {tries} tries{since}, the most it may have before you decide.")
    }
}

/// The start of a text, on one line, in quotation marks.
fn quoted(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut short: String = line.chars().take(MAX_QUOTED).collect();
    if short.len() < line.len() {
        short.push('…');
    }
    format!("“{short}”")
}

/// The end of what a command wrote, on one line, in quotation marks: its last lines say how it ended.
fn quoted_end(output: &str) -> String {
    let lines: Vec<String> = output
        .lines()
        .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|l| !l.is_empty())
        .collect();
    let end = lines[lines.len().saturating_sub(3)..].join(" / ");
    let n = end.chars().count();
    if n > MAX_QUOTED {
        let kept: String = end.chars().skip(n - MAX_QUOTED).collect();
        format!("“…{kept}”")
    } else {
        format!("“{end}”")
    }
}

/// What a failed command came to, from what is kept of it (`workflow_kept`, `command`).
fn command_wrong(step: &str, command: &Value) -> String {
    let run: Vec<String> = command["run"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|w| w.as_str().map(agent::accounts::shell_word))
        .collect();
    let run = quoted(&run.join(" "));
    // A code to end with says nothing to most people; a time limit or a kill does.
    let why = match command["why"].as_str() {
        Some(why) if command["exit_code"].is_null() && !why.is_empty() => format!(": {why}"),
        _ => String::new(),
    };
    let output = command["output"].as_str().unwrap_or("");
    let wrote = if output.trim().is_empty() {
        "It wrote nothing.".to_string()
    } else {
        format!("The end of what it wrote: {}", quoted_end(output))
    };
    format!("The last time, the command {run} in the step “{step}” did not pass{why}. {wrote}")
}

/// What the project's check said when it failed, from what is kept of it (`workflow_kept`, `check`): `why` names the tests
/// that failed, where the check names them.
fn check_wrong(step: &str, check: &Value) -> String {
    let output = check["output"].as_str().unwrap_or("");
    let wrote = if output.trim().is_empty() {
        String::new()
    } else {
        format!(" The end of what it wrote: {}", quoted_end(output))
    };
    if check["online"] == true {
        return format!("The last time, a check failed online.{wrote}");
    }
    let said = if check["result"] == QUICK_FOUND {
        "quick check found something"
    } else {
        "check failed"
    };
    format!(
        "The last time, the project's {said} in the step “{step}”: {}.{wrote}",
        check["why"].as_str().unwrap_or("it did not pass")
    )
}

/// What the agent that sent the item back wrote, from the note kept of its step (`workflow_kept`, `note:STEP`).
fn note_wrong(step: &str, note: &Value) -> String {
    let who = note["agent"]
        .as_str()
        .filter(|a| !a.is_empty())
        .unwrap_or("the agent");
    match note["text"].as_str().map(str::trim) {
        Some(text) if !text.is_empty() => format!(
            "The last time, {who} sent it back from the step “{step}” and wrote: {}",
            quoted(text)
        ),
        _ => {
            format!("The last time, {who} sent it back from the step “{step}” without saying why.")
        }
    }
}

impl Engine {
    /// What the person is told of an item whose step `wanted` has had all its `tries`, `all` in its whole life, when
    /// `word` would have led there.
    pub(super) fn capped_said(
        &self,
        at: &At,
        wanted: &str,
        word: &str,
        tries: i64,
        all: i64,
    ) -> Capped {
        Capped {
            limit: limit_said(&at.name_of(wanted), tries, all),
            wrong: self.what_went_wrong(at, wanted, word).unwrap_or_default(),
        }
    }

    /// The last time the item was sent back, in this round, and why. That is not always the move the limit stopped:
    /// a review sends the work back to be built, the build goes well, and it is the test after it that has no try
    /// left. Back is a step written earlier in the file, or the same one, as the drawn graph has it.
    fn what_went_wrong(&self, at: &At, wanted: &str, word: &str) -> Option<String> {
        let place = |id: &str| {
            at.parsed["steps"]
                .as_array()?
                .iter()
                .position(|s| s["id"] == id)
        };
        let back = |from: &str, to: &str| place(to) <= place(from);
        let (from, word, trigger) = if back(at.step_id(), wanted) {
            (
                at.step_id().to_string(),
                word.to_string(),
                at.trigger.clone(),
            )
        } else {
            let text = |m: &Value, k: &str| m[k].as_str().unwrap_or("").to_string();
            self.moves_of(at.task_id)
                .iter()
                .rev()
                .take_while(|m| m["by"] == "workflow")
                .find(|m| back(&text(m, "from"), &text(m, "to")))
                .map(|m| (text(m, "from"), text(m, "word"), text(m, "trigger")))?
        };
        let step = at.name_of(&from);
        if trigger == "stall_after" {
            return Some(format!(
                "The last time, it stayed in the step “{step}” as long as it may there, with nothing running."
            ));
        }
        let command = self.flow_kept(at.task_id, "command");
        if word == COMMAND_FAILED && command["step"] == from.as_str() && command["result"] == word {
            return Some(command_wrong(&step, &command));
        }
        let check = self.flow_kept(at.task_id, "check");
        if matches!(word.as_str(), COMMAND_FAILED | QUICK_FOUND)
            && check["step"] == from.as_str()
            && check["result"] == word
        {
            return Some(check_wrong(&step, &check));
        }
        let note = self.flow_kept(at.task_id, &format!("note:{from}"));
        Some(if note.is_object() && word != COMMAND_OK {
            note_wrong(&step, &note)
        } else {
            format!("The last time, it came back from the step “{step}”.")
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_round_counts_from_the_persons_last_decision_and_the_visits_stay_as_they_are() {
        let visits = json!({"build": 3, "test": 2});
        // An item from before rounds were kept, or one no person decided about yet: every visit counts, as it did.
        for flow in ["", "{}", "{\"moves\": 4}"] {
            let flow = Flow::of(&json!({ "flow": flow }));
            assert_eq!(flow.tries(&visits, "build"), 3);
            assert_eq!(flow.tries(&visits, "review"), 0);
        }
        let flow = Flow::of(&json!({"flow": "{\"moves\": 4}"})).fresh_round(&visits);
        assert_eq!(flow.tries(&visits, "build"), 0);
        // Kept with the item's row, and through a move of the workflow's; the count of its life's moves stays.
        let kept = Flow::of(&json!({"flow": flow.text()})).rested();
        assert_eq!(
            kept.tries(&json!({"build": 4, "test": 2, "review": 1}), "build"),
            1
        );
        assert_eq!(kept.tries(&json!({"build": 4, "review": 1}), "review"), 1);
        assert_eq!(kept.moves(), 4);
    }

    #[test]
    fn a_limit_is_said_in_plain_words() {
        assert_eq!(
            limit_said("Building", 3, 3),
            "It kept coming back to the step “Building”, which has had 3 tries, the most it may have before you decide."
        );
        assert!(limit_said("Building", 3, 6).contains("3 tries since you last decided (6 in all),"));
        assert!(limit_said("Testing", 1, 1).starts_with("The step “Testing” has had 1 try,"));
        let failed = json!({"run": ["make", "test"], "exit_code": 2, "why": "it ended with 2",
            "output": "one\n\ntwo\n  three\nfour: no date\n"});
        assert_eq!(
            command_wrong("Testing", &failed),
            "The last time, the command “make test” in the step “Testing” did not pass. The end of what it wrote: “two / three / four: no date”"
        );
        let slow = json!({"run": ["make"], "exit_code": null, "why": "it ran longer than 5 seconds and was ended", "output": ""});
        assert_eq!(
            command_wrong("Testing", &slow),
            "The last time, the command “make” in the step “Testing” did not pass: it ran longer than 5 seconds and was ended. It wrote nothing."
        );
        assert_eq!(
            note_wrong("In review", &json!({"agent": "Reviewer", "text": "Not yet:\n\n- no date\n"})),
            "The last time, Reviewer sent it back from the step “In review” and wrote: “Not yet: - no date”"
        );
        assert!(note_wrong("In review", &json!({"agent": "", "text": " "}))
            .ends_with("the agent sent it back from the step “In review” without saying why."));
        // Long texts are cut between characters: the start of what an agent wrote, the end of what a command did.
        let long = "é".repeat(MAX_QUOTED + 1);
        assert_eq!(quoted(&long), format!("“{}…”", "é".repeat(MAX_QUOTED)));
        assert_eq!(quoted_end(&long), format!("“…{}”", "é".repeat(MAX_QUOTED)));
    }
}
