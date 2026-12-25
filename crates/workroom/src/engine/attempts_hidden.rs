//! Hiding who does which attempt until the person has chosen, where they asked for it as they made the work (`hide`,
//! `tries.hidden`). A name one likes, or pays much for, colours the choice.
//!
//! What is left out, everywhere the same: the agent, the account or program, the model, the thinking level, and what was
//! used, as dollars or tokens give the model away ([`LEFT_OUT`]). And the names in what Workroom or a program says of an
//! attempt that stands still ([`words`]): "its account" says as much.
//!
//! **Not** hidden: what an agent wrote itself; what is on the attempt's own page and in the record; and a name the person
//! needs to do something ([`must_act`]): work never stands still for this. It keeps the person from seeing it by the way,
//! and is no secret. The full tasks in the state's `attempts` go on having all of it, as other parts of the page need it.
//!
//! Area: Accounts and agents.

use super::*;

/// What of an attempt's row says who does it, or gives it away.
const LEFT_OUT: [&str; 21] = [
    "kind",
    "named_agent",
    "agent_file",
    "agent_name",
    "agent_notes",
    "agent_learned",
    "agent_skills",
    "agent_tools",
    "agent_messages",
    "model",
    "effort",
    "runs_program",
    "own_agent",
    "agent_on",
    "agent_report",
    "runs_as",
    "runs_as_name",
    "agent",
    "speaker",
    "cost_usd",
    "no_cost",
];

/// Where a row says how the attempt stands, in words that can hold a name.
const SAYS: [&str; 7] = [
    "note",
    "last_turn",
    "waits",
    "line",
    "move",
    "errors",
    "refused",
];

/// Whether who does it is hidden now: `a` is a row of `attempts::tried_rows`.
pub(super) fn is_hidden(a: &Value) -> bool {
    a["hidden"] == json!(1) && a["try_state"] == "open"
}

/// The person has to sign in to the account or put money on it. The program that says so does not know which it is.
fn account_needs_you(text: &str) -> bool {
    runs_as::stopped_on(text) == Some("sign_in") || runs_as::no_money(text)
}

/// The person has to do something about the account or its server, so what is said names it.
fn must_act(text: &str) -> bool {
    account_needs_you(text)
        || runs_as::stopped_on(text) == Some("server")
        || ["budget", "turned off", "model server"]
            .iter()
            .any(|w| text.contains(w))
}

/// `text` as it is said of the attempt `a` while it is hidden: the names it has (`names`, [`Engine::with_names`]) give way
/// to "its account" and the like.
pub(super) fn words(a: &Value, text: &str) -> String {
    let names: Vec<(&str, &str)> = a["names"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|n| Some((n[0].as_str()?, n[1].as_str()?)))
        .collect();
    if !must_act(text) {
        return names
            .iter()
            .fold(text.to_string(), |said, (name, instead)| {
                without(&said, name, instead)
            });
    }
    // Where no account is set up, the program's own sign-in is the one.
    let called = |what: &str| names.iter().find(|(_, instead)| *instead == what);
    match called(ACCOUNT).or(called(PROGRAM)) {
        Some((name, _)) if account_needs_you(text) && !text.contains(name) => {
            let (first, rest) = text.split_at(text.find("; ").unwrap_or(text.len()));
            format!("{first} ({name}){rest}")
        }
        _ => text.to_string(),
    }
}

const ACCOUNT: &str = "its account";
const PROGRAM: &str = "its program";

/// What a program is called, also by itself: its own errors say "Claude", not "Claude Code".
fn program_names(kind: AgentKind) -> Vec<String> {
    let (name, word) = (kind.name(), kind.word());
    let mut names = vec![name.to_string()];
    names.extend(name.strip_suffix(" CLI").map(str::to_string));
    // The word of an account that is a model only is "model", an ordinary one.
    if kind != AgentKind::Model {
        names.push(word.to_string());
        names.push(word[..1].to_uppercase() + &word[1..]);
    }
    names
}

/// `text` with `instead` for each `name` that stands there as a word of its own.
fn without(text: &str, name: &str, instead: &str) -> String {
    let inside = |c: char| c.is_alphanumeric() || "_-/".contains(c);
    let (mut out, mut rest) = (String::new(), text);
    while let Some(at) = rest.find(name) {
        let after = &rest[at + name.len()..];
        out.push_str(&rest[..at]);
        rest = after;
        if out.ends_with(|c| inside(c) || c == '.') || after.starts_with(inside) {
            out.push_str(name);
            continue;
        }
        // Some words are a part of a longer sentence, which goes on after "it waits: ", say. They keep their small letter.
        let mut small = name.starts_with("the ");
        for before in ["the account ", "The account ", "its account "] {
            if out.ends_with(before) {
                out.truncate(out.len() - before.len());
                small = !before.starts_with('T');
            }
        }
        let said = out.trim_end();
        if !small && (said.is_empty() || said.ends_with(['.', '!', '?'])) {
            out.push_str(&instead[..1].to_uppercase());
            out.push_str(&instead[1..]);
        } else {
            out.push_str(instead);
        }
    }
    out + rest
}

/// All that is said in `v`, with [`words`]; and the account beside it, by its id, is left out.
fn words_in(a: &Value, v: &mut Value) {
    match v {
        Value::String(s) => *s = words(a, s),
        Value::Array(all) => all.iter_mut().for_each(|one| words_in(a, one)),
        Value::Object(of) => {
            of.remove("account");
            of.values_mut().for_each(|one| words_in(a, one));
        }
        _ => {}
    }
}

/// What `row` says of how the hidden attempt `a` stands, without its names. The rest of the row stays.
pub(super) fn say_without_names(row: &mut Value, a: &Value) {
    for key in SAYS {
        if !row[key].is_null() {
            words_in(a, &mut row[key]);
        }
    }
}

/// The row of a hidden attempt as a person is shown it, `hidden: true`.
pub(super) fn leave_out(row: &mut Value, a: &Value) {
    for key in LEFT_OUT {
        if row.get(key).is_some() {
            row[key] = Value::Null;
        }
    }
    say_without_names(row, a);
    row["hidden"] = json!(true);
}

impl Engine {
    /// The rows of [`attempts::tried_rows`], read now, each hidden one with the names it goes by.
    pub(super) fn tried_now(&self, only: i64) -> R<Vec<Value>> {
        let mut tried = self.db(|c| attempts::tried_rows(c, only))?;
        self.with_names(&mut tried);
        Ok(tried)
    }

    /// Put on each hidden attempt of `tried` the names that are not said of it, the longest first: `[name, instead]`.
    pub(super) fn with_names(&self, tried: &mut [Value]) {
        for a in tried.iter_mut().filter(|a| is_hidden(a)) {
            a["names"] = json!(self.names_to_hide(a["task_id"].as_i64().unwrap_or(0)));
        }
    }

    fn names_to_hide(&self, task_id: i64) -> Vec<(String, &'static str)> {
        let mut names = Vec::new();
        let id = self.agent_id(task_id);
        if self.agents().account(&id).is_some() {
            names.push((self.account_name(&id), ACCOUNT));
            // Its id is an ordinary word mostly ("work"), so it is a name only where the text says so.
            names.push((format!("the account {id}"), ACCOUNT));
            names.push((format!("{id:?}"), ACCOUNT));
        }
        if let Ok(agent) = self.agent_of_task(task_id) {
            names.extend(
                program_names(agent.kind)
                    .into_iter()
                    .map(|name| (name, PROGRAM)),
            );
            let hosts = agent.reaches().into_iter();
            names.extend(hosts.map(|h| {
                let host = h.rsplit_once(':').map_or(h.as_str(), |(host, _)| host);
                (host.to_string(), "its service")
            }));
        }
        let asked = self.db(|c| {
            db::rows(
                c,
                "SELECT agent_name AS name, 1 AS agent FROM tasks WHERE id = ?1 \
                 UNION SELECT model, 0 FROM tasks WHERE id = ?1 UNION SELECT model, 0 FROM meter WHERE task_id = ?1",
                params![task_id],
            )
        });
        names.extend(asked.unwrap_or_default().iter().filter_map(|r| {
            let instead = match r["agent"] == json!(1) {
                true => "its agent",
                false => "its model",
            };
            Some((r["name"].as_str()?.trim().to_string(), instead))
        }));
        names.retain(|(name, _)| name.chars().count() > 1 && name != "default");
        names.sort_by_key(|(name, _)| std::cmp::Reverse(name.len()));
        names
    }

    /// What is told of a task that stands still, without the names of an attempt whose doer is hidden.
    pub(crate) fn said_of(&self, task_id: i64, text: &str) -> String {
        match self.hidden_attempt(task_id) {
            Some(a) => words(&a, text),
            None => text.to_string(),
        }
    }

    /// The row of an attempt whose doer is hidden now; none for any other task.
    pub(super) fn hidden_attempt(&self, task_id: i64) -> Option<Value> {
        let tried = self.tried_now(task_id).ok()?;
        tried
            .into_iter()
            .find(|a| a["task_id"] == json!(task_id) && is_hidden(a))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(text: &str) -> String {
        let a = json!({"names": [["Claude Code", "its program"], ["Work plan", ACCOUNT], ["opus-5", "its model"],
            ["claude", "its program"], ["Ada", "its agent"], ["the account work", ACCOUNT]]});
        words(&a, text)
    }

    #[test]
    fn what_stands_still_is_said_without_a_name() {
        for (text, want) in [
            (
                "The account Work plan reached its usage limit; it goes on at 9:00",
                "Its account reached its usage limit; it goes on at 9:00",
            ),
            (
                "Not started: the account Work plan rests",
                "Not started: its account rests",
            ),
            (
                "Claude Code ended. Ada did not answer",
                "Its program ended. Its agent did not answer",
            ),
            (
                "claude said: no model opus-5",
                "Its program said: no model its model",
            ),
            // A part of a word, of a path or of another name is none of them.
            (
                "its workings at ~/.claude/x and claude-like Adas",
                "its workings at ~/.claude/x and claude-like Adas",
            ),
            ("its work is kept", "its work is kept"),
            ("the account work rests", "its account rests"),
        ] {
            assert_eq!(said(text), want);
        }
    }

    #[test]
    fn a_program_that_names_itself_in_its_error_is_not_named() {
        for (kind, text, want) in [
            (
                AgentKind::Claude,
                "Claude AI usage limit reached|1790578200",
                "Its program AI usage limit reached|1790578200",
            ),
            (
                AgentKind::Copilot,
                "GitHub Copilot ended; Copilot said no",
                "Its program ended; its program said no",
            ),
            (
                AgentKind::Model,
                "the model said nothing",
                "the model said nothing",
            ),
        ] {
            let mut names = program_names(kind);
            names.sort_by_key(|name| std::cmp::Reverse(name.len()));
            let names: Vec<_> = names.iter().map(|name| json!([name, PROGRAM])).collect();
            assert_eq!(words(&json!({"names": names}), text), want);
        }
    }

    #[test]
    fn what_the_person_has_to_act_on_is_named() {
        for text in [
            "the budget month (the account Work plan) is used up",
            "This task runs Work plan, which is turned off, so it cannot take a turn",
            "the model server of Work plan doesn't answer",
        ] {
            assert_eq!(said(text), text);
        }
        assert_eq!(
            said("Not logged in. Please run /login; nothing was done"),
            "Not logged in. Please run /login (Work plan); nothing was done"
        );
        assert_eq!(
            said("it reported: Credit balance is too low"),
            "it reported: Credit balance is too low (Work plan)"
        );
        assert_eq!(
            said("the account Work plan is out of credits"),
            "the account Work plan is out of credits"
        );
        // A limit that resets needs nobody.
        assert_eq!(
            said("Work plan: You've hit your limit"),
            "Its account: You've hit your limit"
        );
        // With no account set up it is the program that is named, and never the model.
        let a = json!({"names": [["a-long-model-name", "its model"], ["Claude Code", PROGRAM]]});
        assert_eq!(
            words(&a, "Not logged in. Please run /login"),
            "Not logged in. Please run /login (Claude Code)"
        );
    }

    #[test]
    fn a_hidden_row_has_no_name_and_no_use() {
        let a = json!({"names": [["Work plan", ACCOUNT]]});
        let mut row = json!({"id": 3, "title": "Ask Work plan", "model": "opus-5", "cost_usd": 1.5,
            "waits": {"for": "limit", "account": "work", "words": "the account Work plan rests"}});
        leave_out(&mut row, &a);
        assert_eq!(
            row,
            json!({"id": 3, "title": "Ask Work plan", "model": null, "cost_usd": null, "hidden": true,
                "waits": {"for": "limit", "words": "its account rests"}})
        );
    }
}
