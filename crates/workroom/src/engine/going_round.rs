//! An agent that asks for the very same thing over and over: the one rule, for every kind of agent.
//!
//! What counts is the same tool with the same input giving the same answer, answered within [`QUICK`], wherever it stands
//! among the last [`LAST`] calls: whatever else is called in between, an edit too, as an edit that matters changes the
//! answer. Another answer begins that call's count anew. A call that took [`WAITED`] was a real wait, as of an agent that
//! sleeps and looks again, and begins every count anew; so does a message that goes into the turn. A helper agent's
//! calls are counted for that helper alone. At [`TELL_AT`] the agent is told, once for a whole circle of calls, where its
//! program takes words during a turn (Claude Code); at [`END_AT`] Workroom ends the turn ([`Engine::end_by_workroom`],
//! which any other rule can use as well).
//!
//! The count is the turn's own ([`TurnEnd::rounds`]). Of inputs and answers only fingerprints are kept, taken of the
//! whole and not of what the page shows, so two long answers that differ far down are two answers.
//!
//! Area: Turns.

use super::*;
use sha2::{Digest, Sha256};
use std::collections::VecDeque;
use std::time::Instant;

/// Among so many calls, the newest with them, the same one is counted.
const LAST: usize = 500;
/// At so many of one call the agent is told.
const TELL_AT: usize = 20;
/// At so many the turn is ended.
const END_AT: usize = 100;
/// A call answered no sooner than this is not counted.
const QUICK: Duration = Duration::from_secs(3);
/// One answered no sooner than this was waiting for something: every count begins anew.
const WAITED: Duration = Duration::from_secs(5);
/// How much of what the agent asked for is named.
const NAMED: usize = 120;
/// Titles that only name the tool which runs a command, and not the command.
const SHELLS: [&str; 4] = ["bash", "sh", "shell", "terminal"];

type Print = [u8; 32];

fn print(v: &Value) -> Print {
    Sha256::digest(v.to_string()).into()
}

/// [`QUICK`] and [`WAITED`], or what a test says in the place of both: milliseconds, or a file that holds them now.
fn limits() -> (Duration, Duration) {
    let said = test_hook!("WORKROOM_TEST_QUICK_CALL_MS");
    let said = said.map(|s| std::fs::read_to_string(&s).unwrap_or(s));
    crate::test_hooks::number(said.map(|s| s.trim().to_string()))
        .map(Duration::from_millis)
        .map_or((QUICK, WAITED), |both| (both, both))
}

/// What a call asks for: its fingerprint, and its name for people.
struct Asked {
    print: Print,
    what: String,
}

impl Asked {
    fn new(name: &str, input: &Value, all: &Value) -> Asked {
        let what = match input["command"].as_str() {
            Some(command) if name.contains(command) => name.to_string(),
            Some(command) => format!("{name}: {command}"),
            None if input.is_null() => name.to_string(),
            None => format!("{name} {input}"),
        };
        let line = what.split_whitespace().collect::<Vec<_>>().join(" ");
        Asked {
            print: print(all),
            what: clip_clean(&line, NAMED),
        }
    }

    /// Of Claude Code's: without the words Bash's `description` has for the person, which change nothing of what runs.
    fn of_claude(block: &Value) -> Asked {
        let name = block["name"].as_str().unwrap_or("a tool");
        let mut input = block["input"].clone();
        if let Some(fields) = input.as_object_mut().filter(|_| name == "Bash") {
            fields.remove("description");
        }
        Asked::new(name, &input, &json!([name, input]))
    }

    /// Of an ACP agent's call, as all its updates left it. None where it never said what it asks for: no input, or only
    /// a part of one, and no command as its title (a title that is only the tool's name is none).
    fn of_acp(call: &Value) -> Option<Asked> {
        let input = &call["rawInput"];
        let name = call["title"].as_str().unwrap_or("a tool");
        let known = if input.is_null() {
            let title = name.trim().to_lowercase();
            let is = |v: &Value| v.as_str().is_some_and(|v| v.to_lowercase() == title);
            let only_named = is(&call["kind"]) || is(&call["name"]);
            call["kind"] == "execute"
                && call["title"].is_string()
                && !(title.is_empty() || only_named || SHELLS.contains(&&*title))
        } else {
            input["partialArgs"].is_null()
        };
        let all = json!([name, call["kind"], input, call["locations"]]);
        known.then(|| Asked::new(name, input, &all))
    }
}

/// A call that has begun and has no answer yet.
struct Call {
    who: String,
    /// When it began, or, where an ACP agent says that, when it began to run.
    since: Instant,
    /// Claude Code's, said whole as the call begins.
    asked: Option<Asked>,
    /// An ACP agent's, as its updates have it so far, and of its answer: the newest content and output, and what it
    /// printed, which comes in parts that are not cut at the same places each time.
    acp: Value,
    content: Option<Print>,
    output: Option<Print>,
    printed: Sha256,
}

impl Call {
    fn new(who: &str, since: Instant, asked: Option<Asked>) -> Call {
        Call {
            who: who.to_string(),
            since,
            asked,
            acp: json!({}),
            content: None,
            output: None,
            printed: Sha256::new(),
        }
    }
}

/// The last calls of the turn's agent, or of one helper.
#[derive(Default)]
struct Row {
    /// At most [`LAST`], the newest last: what each asked for and its answer. Empty is one that is not counted, or no
    /// more. No two of them ask for the same and have different answers.
    last: VecDeque<Option<(Print, Print)>>,
    /// What the agent was told of, while that stands in `last`.
    told: Option<Print>,
}

impl Row {
    /// One more call, empty when it is not counted: how many of the last ones are this one, with it.
    fn and(&mut self, call: Option<(Print, Print)>) -> usize {
        if self.last.len() == LAST {
            self.last.pop_front();
        }
        if let Some((asked, answer)) = call {
            let changed = |p: &(Print, Print)| p.0 == asked && p.1 != answer;
            for past in &mut self.last {
                if past.as_ref().is_some_and(changed) {
                    *past = None;
                }
            }
        }
        let mut still = self.last.iter().flatten();
        self.told = self.told.filter(|told| still.any(|p| p.0 == *told));
        self.last.push_back(call);
        call.map_or(0, |_| self.last.iter().filter(|p| **p == call).count())
    }
}

/// What the rule says after an answer.
#[derive(Debug, PartialEq)]
pub(super) enum Step {
    Nothing,
    /// Tell the agent: what it asked for, and whether a helper of it did.
    Tell(String, bool),
    /// End the turn, for this reason.
    End(String),
}

/// Where a turn stands by the rule.
#[derive(Default)]
pub(super) struct Rounds {
    calls: HashMap<String, Call>,
    /// By whose they are: empty for the turn's own agent, else the call that started the helper.
    rows: HashMap<String, Row>,
    /// How many messages had gone into the turn when the rows were last looked at ([`Live::went_in`]).
    messages: usize,
    /// When the last call was answered.
    answered: Option<Instant>,
}

impl Rounds {
    /// Claude Code calls a tool, for the helper `who` or itself.
    pub(super) fn claude_calls(&mut self, who: &str, block: &Value, now: Instant) {
        let id = block["id"].as_str().unwrap_or("").to_string();
        let call = Call::new(who, now, Some(Asked::of_claude(block)));
        self.calls.insert(id, call);
    }

    /// A tool of Claude Code's answered.
    pub(super) fn claude_answer(&mut self, block: &Value, went_in: usize, now: Instant) -> Step {
        let id = block["tool_use_id"].as_str().unwrap_or("");
        // The answer to the call that started a helper: the helper has ended.
        self.rows.remove(id);
        let Some(call) = self.calls.remove(id) else {
            return Step::Nothing;
        };
        let answer = print(&json!([block["content"], block["is_error"]]));
        self.answered(
            &call.who,
            call.asked,
            answer,
            now - call.since,
            went_in,
            now,
        )
    }

    /// A `tool_call` or `tool_call_update` of an ACP agent: a call begins, says more of itself, or is answered.
    pub(super) fn acp(&mut self, u: &Value, went_in: usize, now: Instant) -> Step {
        let id = u["toolCallId"].as_str().unwrap_or("");
        let done = matches!(u["status"].as_str(), Some("completed" | "failed"));
        if u["sessionUpdate"] == "tool_call" && !self.calls.contains_key(id) {
            // One told of only once it is over may have taken all the time since the answer before it.
            let since = self.answered.filter(|_| done).unwrap_or(now);
            self.calls
                .insert(id.to_string(), Call::new("", since, None));
        }
        let Some(call) = self.calls.get_mut(id) else {
            return Step::Nothing;
        };
        // Until it runs, the model may still be writing what it asks for (Pi's): that is no wait.
        if call.acp["status"] == "pending" && u["status"] == "in_progress" {
            call.since = now;
        }
        acp::merge_call(&mut call.acp, u);
        if u["name"].is_string() {
            call.acp["name"] = u["name"].clone();
        }
        if let Some(parts) = u["content"].as_array() {
            // A terminal has an id of its own in each call, and what it printed comes apart from it.
            let said: Vec<&Value> = parts.iter().filter(|p| p["type"] != "terminal").collect();
            call.content = Some(print(&json!(said)));
        }
        if !u["rawOutput"].is_null() {
            call.output = Some(print(&u["rawOutput"]));
        }
        if let Some(data) = u["_meta"]["terminal_output"]["data"].as_str() {
            call.printed.update(data);
        }
        if !done {
            return Step::Nothing;
        }
        let Some(call) = self.calls.remove(id) else {
            return Step::Nothing;
        };
        let printed: Print = call.printed.finalize().into();
        let exit = &u["_meta"]["terminal_exit"]["exit_code"];
        let answer = print(&json!([
            u["status"],
            call.content,
            call.output,
            printed,
            exit
        ]));
        let asked = Asked::of_acp(&call.acp);
        self.answered("", asked, answer, now - call.since, went_in, now)
    }

    /// The rule: one more call of `who` was answered, after `took`.
    fn answered(
        &mut self,
        who: &str,
        asked: Option<Asked>,
        answer: Print,
        took: Duration,
        went_in: usize,
        now: Instant,
    ) -> Step {
        self.answered = Some(now);
        if std::mem::replace(&mut self.messages, went_in) != went_in {
            self.rows.clear();
        }
        let (quick, waited) = limits();
        if took >= waited {
            self.rows.remove(who);
            return Step::Nothing;
        }
        let asked = asked.filter(|_| took < quick);
        let row = self.rows.entry(who.to_string()).or_default();
        let times = row.and(asked.as_ref().map(|a| (a.print, answer)));
        let helper = !who.is_empty();
        match (asked, times) {
            (Some(asked), TELL_AT) if row.told.is_none() => {
                row.told = Some(asked.print);
                Step::Tell(asked.what, helper)
            }
            (Some(asked), END_AT) => Step::End(format!(
                "{} asked for the same thing {END_AT} times and got the same answer each time, so Workroom stopped it: {}",
                if helper {
                    "A helper of the agent"
                } else {
                    "The agent"
                },
                asked.what
            )),
            _ => Step::Nothing,
        }
    }
}

impl Engine {
    /// Do what the rule says.
    pub(super) fn after_round(
        &self,
        live: &Arc<Live>,
        ctx: &TurnCtx,
        step: Step,
        end: &mut TurnEnd,
    ) {
        match step {
            Step::Nothing => {}
            Step::Tell(what, helper) => self.tell_it_goes_round(live, ctx, &what, helper),
            Step::End(why) => {
                if end.error.is_none() && self.end_by_workroom(live, ctx.turn_id, &why, "") {
                    end.error = Some(why);
                }
            }
        }
    }

    /// Tell the agent in the turn, the way a person's message goes into one. It is no message that begins the count
    /// anew. A program that takes no words during a turn is told nothing.
    fn tell_it_goes_round(&self, live: &Live, ctx: &TurnCtx, what: &str, helper: bool) {
        if lock(&live.steerable).is_none() {
            return;
        }
        let who = if helper {
            "A helper agent of yours"
        } else {
            "You"
        };
        let text = format!(
            "[Workroom] {who} asked for the same thing {TELL_AT} times, and the answer was the same each time: \
             {what}\nAsking again will not change it. Go on another way, or say what you are missing."
        );
        let message = json!({"type": "user", "message": {"role": "user", "content": [{"type": "text", "text": text}]},
            "parent_tool_use_id": null});
        // The turn is ending: there is nobody to tell.
        if self.send(live, ctx, &message).is_err() {
            return;
        }
        let who = if helper { "a helper of it" } else { "it" };
        self.tell(ctx.task_id, ctx.sid, &format!(
            "Workroom told the agent that {who} asked for the same thing {TELL_AT} times and got the same answer each time: {what}"
        ));
        self.note(
            ctx.task_id,
            "workroom",
            "agent.goes_round",
            json!({"session": ctx.sid, "turn": ctx.turn_id, "times": TELL_AT, "what": what, "helper": helper}),
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A turn whose calls are answered at times the test says.
    struct Turn {
        rounds: Rounds,
        now: Instant,
        messages: usize,
        n: usize,
    }

    impl Turn {
        fn new() -> Turn {
            Turn {
                rounds: Rounds::default(),
                now: Instant::now(),
                messages: 0,
                n: 0,
            }
        }

        fn claude(&mut self, who: &str, name: &str, input: Value, answer: Value, ms: u64) -> Step {
            self.n += 1;
            let call = json!({"id": self.n.to_string(), "name": name, "input": input});
            self.rounds.claude_calls(who, &call, self.now);
            self.now += Duration::from_millis(ms);
            let answer = json!({"tool_use_id": self.n.to_string(), "content": answer});
            self.rounds.claude_answer(&answer, self.messages, self.now)
        }

        /// `times` calls of one command; what the rule said that was not nothing, and at which of them.
        fn same(&mut self, times: usize) -> Vec<(usize, Step)> {
            self.many(times, |t, _| {
                t.claude("", "Bash", json!({"command": "ls"}), json!("a"), 10)
            })
        }

        fn many(
            &mut self,
            times: usize,
            mut one: impl FnMut(&mut Turn, usize) -> Step,
        ) -> Vec<(usize, Step)> {
            (1..=times)
                .map(|n| (n, one(self, n)))
                .filter(|(_, step)| *step != Step::Nothing)
                .collect()
        }

        fn acp(&mut self, updates: &[Value]) -> Step {
            self.n += 1;
            let mut last = Step::Nothing;
            for (i, u) in updates.iter().enumerate() {
                let mut u = u.clone();
                u["toolCallId"] = json!(format!("call-{}", self.n));
                u["sessionUpdate"] = json!(["tool_call", "tool_call_update"][i.min(1)]);
                last = self.rounds.acp(&u, self.messages, self.now);
                self.now += Duration::from_millis(1);
            }
            last
        }
    }

    fn at(said: &[(usize, Step)]) -> Vec<usize> {
        said.iter().map(|(n, _)| *n).collect()
    }

    #[test]
    fn the_word_comes_once_at_20_and_the_end_at_100() {
        let mut t = Turn::new();
        assert!(t.same(19).is_empty());
        let said = t.same(200);
        assert_eq!(at(&said), [1, 81]);
        assert_eq!(said[0].1, Step::Tell("Bash: ls".into(), false));
        assert_eq!(
            said[1].1,
            Step::End("The agent asked for the same thing 100 times and got the same answer each time, so Workroom stopped it: Bash: ls".into())
        );
    }

    /// Bash asked for `command`, and answered with `answer` after `ms`.
    fn bash(t: &mut Turn, command: &str, answer: &str, ms: u64) -> Step {
        t.claude("", "Bash", json!({"command": command}), json!(answer), ms)
    }

    #[test]
    fn what_else_is_called_between_clears_nothing() {
        // An edit with a longer name each time, the file run with a new output, and the same lines read again.
        let round = |t: &mut Turn, n: usize| {
            let edit = json!({"file_path": "a.py", "new_string": "x".repeat(n)});
            t.claude("", "Edit", edit, json!("edited"), 10);
            bash(t, "python3 a.py", &format!("{n}"), 10);
            t.claude("", "Read", json!({"file_path": "a.py"}), json!("same"), 10)
        };
        let said = Turn::new().many(100, round);
        assert_eq!(at(&said), [20, 100]);
        assert!(
            matches!(&said[1].1, Step::End(why) if why.ends_with(r#": Read {"file_path":"a.py"}"#))
        );
        // A, B, A, B: the word comes for the first of them alone.
        let said = Turn::new().many(199, |t, n| bash(t, ["pwd", "ls"][n % 2], "same", 10));
        assert_eq!(at(&said), [39, 199]);
        assert_eq!(said[0].1, Step::Tell("Bash: ls".into(), false));
    }

    #[test]
    fn another_answer_begins_that_calls_count_anew_and_no_other() {
        let mut t = Turn::new();
        assert!(t.many(19, |t, _| bash(t, "ls", "old", 10)).is_empty());
        assert!(t.many(19, |t, _| bash(t, "pwd", "a", 10)).is_empty());
        assert_eq!(at(&t.many(99, |t, _| bash(t, "ls", "new", 10))), [20]);
        // `pwd` stands at 19 still; the word is out for `ls`, until the answer of `ls` is another one.
        assert!(t.many(1, |t, _| bash(t, "pwd", "a", 10)).is_empty());
        assert_eq!(at(&t.many(80, |t, _| bash(t, "ls", "newer", 10))), [20]);
        assert_eq!(at(&t.many(80, |t, _| bash(t, "pwd", "a", 10))), [80]);
        // A test run again after each edit, whose answer changes now and then.
        let tested = |t: &mut Turn, n: usize| {
            bash(t, &format!("edit {n}"), "", 10);
            bash(t, "test", &format!("{} failed", n / 8), 10)
        };
        assert!(Turn::new().many(30, tested).is_empty());
        // The output of a command in the background, looked at without any sleep.
        let look = |t: &mut Turn, n| bash(t, "tail log", ["runs", "over"][n / 61], 10);
        assert_eq!(at(&Turn::new().many(61, look)), [20]);
    }

    #[test]
    fn only_the_last_500_calls_count() {
        let others = |t: &mut Turn, n| t.many(n, |t, n| bash(t, &format!("{n}"), "", 10));
        for (between, said) in [(480, &[1][..]), (481, &[]), (500, &[])] {
            let mut t = Turn::new();
            assert!(t.same(19).is_empty());
            assert!(others(&mut t, between).is_empty());
            assert_eq!(at(&t.same(1)), said, "{between}");
        }
        // The one it was told of is out of them: it is told anew.
        let mut t = Turn::new();
        assert_eq!(at(&t.same(20)), [20]);
        others(&mut t, 500);
        assert_eq!(at(&t.same(20)), [20]);
    }

    #[test]
    fn a_real_wait_and_a_message_begin_every_count_anew() {
        for ms in [5000, 30_000] {
            let apart = |t: &mut Turn, _| {
                bash(t, "sleep", "", ms);
                bash(t, "look", "still running", 10)
            };
            assert!(Turn::new().many(300, apart).is_empty());
            let in_one = |t: &mut Turn, _| bash(t, "sleep; look", "still running", ms);
            assert!(Turn::new().many(300, in_one).is_empty());
            let tool = |t: &mut Turn, _| {
                let run = json!({"run": 7});
                t.claude("", "mcp__workroom__wait_for", run, json!("not over"), ms);
                bash(t, "look", "still running", 10)
            };
            assert!(Turn::new().many(300, tool).is_empty());
        }
        // One of 3 to 5 seconds neither counts nor clears.
        for ms in [3000, 4999] {
            let mut t = Turn::new();
            assert!(t.same(19).is_empty());
            assert!(t.many(300, |t, _| bash(t, "ls", "a", ms)).is_empty());
            assert_eq!(at(&t.same(1)), [1]);
        }
        let mut t = Turn::new();
        assert_eq!(at(&t.same(95)), [20]);
        t.messages += 1;
        assert_eq!(at(&t.same(99)), [20]);
    }

    #[test]
    fn whole_answers_are_compared_and_words_for_the_person_are_not() {
        let mut t = Turn::new();
        let long = |t: &mut Turn, n| {
            let answer = json!(format!("{}{n}", "x".repeat(50_000)));
            t.claude("", "Read", json!({"file_path": "a"}), answer, 10)
        };
        assert!(t.many(150, long).is_empty());
        let picture = |t: &mut Turn, n| {
            let answer = json!([{"type": "image", "source": {"data": format!("{n}")}}]);
            t.claude("", "Read", json!({"file_path": "a"}), answer, 10)
        };
        assert!(t.many(150, picture).is_empty());
        let described = |t: &mut Turn, n| {
            let input = json!({"command": "ls", "description": format!("Look, try {n}")});
            t.claude("", "Bash", input, json!("a"), 10)
        };
        assert_eq!(at(&t.many(100, described)), [20, 100]);
        // Only Bash's: another tool's `description` may be what it is asked.
        let described = |t: &mut Turn, n| {
            t.claude(
                "",
                "Agent",
                json!({"description": format!("{n}")}),
                json!("a"),
                10,
            )
        };
        assert!(t.many(150, described).is_empty());
    }

    #[test]
    fn a_helpers_calls_count_for_it_alone() {
        let mut t = Turn::new();
        let both = |t: &mut Turn, n: usize| {
            let who = ["", "helper"][n % 2];
            t.claude(who, "Bash", json!({"command": "ls"}), json!("a"), 10)
        };
        let said = t.many(200, both);
        assert_eq!(at(&said), [39, 40, 199, 200]);
        assert_eq!(said[0].1, Step::Tell("Bash: ls".into(), true));
        assert!(
            matches!(&said[2].1, Step::End(why) if why.starts_with("A helper of the agent asked"))
        );
        // A helper's long wait is none of the agent's, and what is kept of a helper goes when it ends.
        let mut t = Turn::new();
        assert!(t.same(19).is_empty());
        t.claude(
            "helper",
            "Bash",
            json!({"command": "sleep"}),
            json!(""),
            5000,
        );
        t.claude("helper", "Bash", json!({"command": "ls"}), json!("a"), 10);
        let ended = json!({"tool_use_id": "helper", "content": "done"});
        t.rounds.claude_answer(&ended, 0, t.now);
        assert!(t.rounds.rows.keys().eq([""]));
        assert_eq!(at(&t.same(1)), [1]);
    }

    #[test]
    fn a_token_in_what_was_asked_is_not_named() {
        let token = format!("sk-ant-oat01-{}", "Ab1".repeat(30));
        let asked = Asked::of_claude(
            &json!({"name": "Bash", "input": {"command": format!("echo\n{token}")}}),
        );
        assert!(
            asked.what.starts_with("Bash: echo ") && !asked.what.contains("Ab1Ab1"),
            "{}",
            asked.what
        );
        // A long one is cut, and the cut says how much it left out.
        let long = json!({"name": "Bash", "input": {"command": "x ".repeat(5000)}});
        assert!(Asked::of_claude(&long).what.len() <= NAMED + 40);
    }

    #[test]
    fn an_acp_call_is_what_its_updates_make_of_it() {
        // Pi's: the command only in a later title, a terminal of its own each time, and what it printed in parts that
        // are cut anywhere.
        let pi = |t: &mut Turn, n: usize, printed: &str, exit: i64| {
            let cut = n % printed.len();
            let part = |data: &str| json!({"status": "in_progress", "_meta": {"terminal_output": {"data": data}}});
            t.acp(&[
                json!({"title": "bash", "kind": "execute", "status": "pending", "content": [{"type": "terminal", "terminalId": format!("t{n}")}]}),
                json!({"title": "make x", "status": "in_progress"}),
                part(&printed[..cut]),
                part(&printed[cut..]),
                json!({"status": "completed", "_meta": {"terminal_exit": {"terminal_id": format!("t{n}"), "exit_code": exit}}}),
            ])
        };
        let mut t = Turn::new();
        let said = t.many(100, |t, n| pi(t, n, "all the same", 0));
        assert_eq!(at(&said), [20, 100]);
        assert_eq!(said[0].1, Step::Tell("make x".into(), false));
        assert!(t
            .many(150, |t, n| pi(t, n, &format!("printed {n}"), 0))
            .is_empty());
        // The answer said before the last update, as its content or as its output.
        for key in ["content", "rawOutput"] {
            let early = |t: &mut Turn, n: usize| {
                let said = json!([{"type": "content", "content": {"type": "text", "text": format!("{n}")}}]);
                let mut more = json!({"status": "in_progress"});
                more[key] = said;
                t.acp(&[
                    json!({"title": "look", "rawInput": {"a": 1}}),
                    more,
                    json!({"status": "completed"}),
                ])
            };
            assert!(t.many(150, early).is_empty(), "{key}");
        }
        // The input said late, and never said whole.
        let late = |t: &mut Turn, input: Value| {
            t.acp(&[
                json!({"title": "read", "kind": "read", "status": "pending"}),
                json!({"rawInput": input}),
                json!({"status": "completed"}),
            ])
        };
        assert_eq!(at(&t.many(20, |t, _| late(t, json!({"path": "a"})))), [20]);
        assert!(t.many(150, |t, n| late(t, json!({"path": n}))).is_empty());
        assert!(t
            .many(150, |t, _| late(t, json!({"partialArgs": "{"})))
            .is_empty());
        assert!(t.many(150, |t, _| late(t, Value::Null)).is_empty());
        // No input, and a title that only names the tool: by itself, as its kind or as the name in the update.
        for (title, said) in [("bash", 0), ("Execute", 0), ("run_it", 0), ("make x", 2)] {
            let call =
                json!({"title": title, "name": "run_it", "kind": "execute", "status": "pending"});
            let done = json!({"status": "completed"});
            let titled = |t: &mut Turn, _| t.acp(&[call.clone(), done.clone()]);
            assert_eq!(Turn::new().many(150, titled).len(), said, "{title}");
        }
    }

    #[test]
    fn the_time_an_acp_call_takes_to_be_written_is_no_wait() {
        let call = |t: &mut Turn, input: String, written: u64, ran: u64| {
            t.n += 1;
            let mut last = Step::Nothing;
            for (status, ms) in [("pending", written), ("in_progress", ran), ("completed", 0)] {
                let u = json!({"sessionUpdate": "tool_call", "toolCallId": t.n.to_string(),
                    "title": "tool", "rawInput": {"it": input}, "status": status});
                last = t.rounds.acp(&u, t.messages, t.now);
                t.now += Duration::from_millis(ms);
            }
            last
        };
        let edit_and_read = |t: &mut Turn, n: usize| {
            call(t, format!("edit {n}"), 6000, 5);
            call(t, "read".into(), 10, 5)
        };
        assert_eq!(at(&Turn::new().many(100, edit_and_read)), [20, 100]);
        let wait_and_read = |t: &mut Turn, _| {
            call(t, "sleep".into(), 10, 5000);
            call(t, "read".into(), 10, 5)
        };
        assert!(Turn::new().many(150, wait_and_read).is_empty());
    }

    #[test]
    fn a_call_told_of_once_it_is_over_took_the_time_since_the_answer_before() {
        let over = [json!({"title": "look", "rawInput": {"a": 1}, "status": "completed"})];
        let mut t = Turn::new();
        assert_eq!(at(&t.many(20, |t, _| t.acp(&over))), [20]);
        let slowly = |t: &mut Turn, _| {
            t.now += QUICK;
            t.acp(&over)
        };
        assert!(t.many(150, slowly).is_empty());
        // An update of a call that has ended is no call.
        t.now += Duration::from_millis(1);
        let late = json!({"sessionUpdate": "tool_call_update", "toolCallId": "call-3", "status": "completed"});
        assert_eq!(t.rounds.acp(&late, 0, t.now), Step::Nothing);
        assert!(t.rounds.calls.is_empty());
    }
}
