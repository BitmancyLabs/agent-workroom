//! An agent that asks for the very same thing over and over: the one rule, for every kind of agent.
//!
//! What counts is the same tool with the same input giving the same answer, one after another in one turn, each answered
//! within [`QUICK`]; or a circle of up to [`WIDEST`] calls walked again and again, each call with the answer it had the
//! round before (the one call after itself is the circle of one). Another call than the circle's next, another answer, a
//! call that takes its time (it waits, as one that sleeps and looks again) or a message that goes into the turn begins
//! the count anew. A helper agent's calls are counted for that helper alone. After [`TELL_AT`] calls, not rounds, the
//! agent is told, once, where its program takes words during a turn (Claude Code); after [`END_AT`] Workroom ends the
//! turn ([`Engine::end_by_workroom`], which any other rule can use as well).
//!
//! The count is the turn's own ([`TurnEnd::rounds`]). Of inputs and answers only fingerprints are compared, taken of the
//! whole and not of what the page shows, so two long answers that differ far down are two answers.
//!
//! Area: Turns.

use super::*;
use sha2::{Digest, Sha256};
use std::time::Instant;

/// Of how many calls a circle may be. A wider one is not noticed.
const WIDEST: usize = 4;
/// After so many calls of one circle in a row the agent is told.
const TELL_AT: u32 = 20;
/// After so many the turn is ended.
const END_AT: u32 = 100;
/// A call answered later than this was waiting for something, and is none of them.
const QUICK: Duration = Duration::from_secs(3);
/// How much of what the agent asked for is named.
const NAMED: usize = 120;

type Print = [u8; 32];

fn print(v: &Value) -> Print {
    Sha256::digest(v.to_string()).into()
}

/// [`QUICK`], or what a test says in its place: milliseconds, or a file that holds them now.
fn quick() -> Duration {
    let said = test_hook!("WORKROOM_TEST_QUICK_CALL_MS");
    let said = said.map(|s| std::fs::read_to_string(&s).unwrap_or(s));
    crate::test_hooks::number(said.map(|s| s.trim().to_string()))
        .map_or(QUICK, Duration::from_millis)
}

/// What a call asks for: its fingerprint, and its name for people.
#[derive(Clone)]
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
    /// a part of one, and no command as its title.
    fn of_acp(call: &Value) -> Option<Asked> {
        let input = &call["rawInput"];
        let known = if input.is_null() {
            call["kind"] == "execute" && call["title"].is_string()
        } else {
            input["partialArgs"].is_null()
        };
        let name = call["title"].as_str().unwrap_or("a tool");
        let all = json!([name, call["kind"], input, call["locations"]]);
        known.then(|| Asked::new(name, input, &all))
    }
}

/// A call that has begun and has no answer yet.
struct Call {
    who: String,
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

/// One answered call of a [`Row`].
struct Past {
    asked: Asked,
    answer: Print,
}

/// The last calls of the turn's agent, or of one helper.
#[derive(Default)]
struct Row {
    /// At most [`WIDEST`], the newest last. No two of them ask for the same and have different answers.
    last: Vec<Past>,
    /// For a circle of one call, of two and so on: how many calls in a row were the same as the one a round before.
    again: [u32; WIDEST],
}

impl Row {
    /// One more call: how many in a row, up to this one, walk one circle, and of how many calls that circle is.
    fn and(&mut self, call: Past) -> (u32, usize) {
        let same = |p: &Past| p.asked.print == call.asked.print;
        if self.last.iter().any(|p| same(p) && p.answer != call.answer) {
            *self = Row::default();
        }
        let (mut times, mut size) = (1, 1);
        for (n, again) in self.again.iter_mut().enumerate() {
            let round_before = self.last.iter().rev().nth(n);
            *again = if round_before.is_some_and(same) {
                *again + 1
            } else {
                0
            };
            // The first round counts too. A circle walked twice is no circle of its own: of equal counts the first,
            // which is of the fewest calls, stands.
            let walked = *again + n as u32 + 1;
            if *again > 0 && walked > times {
                (times, size) = (walked, n + 1);
            }
        }
        if self.last.len() == WIDEST {
            self.last.remove(0);
        }
        self.last.push(call);
        (times, size)
    }

    /// The circle of `size` calls that was walked for `times` calls, from the call it began with: how many different
    /// things it asks for, and all its calls by name.
    fn circle(&self, times: u32, size: usize) -> (usize, String) {
        let mut calls: Vec<&Asked> = self.last.iter().map(|p| &p.asked).collect();
        calls.drain(..calls.len() - size);
        calls.rotate_right(times as usize % size);
        let things: HashSet<Print> = calls.iter().map(|a| a.print).collect();
        let names: Vec<&str> = calls.iter().map(|a| a.what.as_str()).collect();
        (things.len(), names.join(", then "))
    }
}

/// "the same thing 20 times in a row", or of a circle "the same 2 things in turn 20 times".
fn the_same(things: usize, times: u32) -> String {
    match things {
        1 => format!("the same thing {times} times in a row"),
        _ => format!("the same {things} things in turn {times} times"),
    }
}

/// "answer", or of a circle "answers".
fn answers(things: usize) -> &'static str {
    ["answers", "answer"][usize::from(things == 1)]
}

/// What the rule says after an answer.
#[derive(Debug, PartialEq)]
pub(super) enum Step {
    Nothing,
    /// Tell the agent: what it asked for, and whether a helper of it did.
    Tell(String, bool),
    /// The same of a circle: how many different things it asks for, all its calls, and whether a helper walks it.
    TellCircle(usize, String, bool),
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
        acp::merge_call(&mut call.acp, u);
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
        let Some(asked) = asked.filter(|_| took < quick()) else {
            self.rows.remove(who);
            return Step::Nothing;
        };
        let row = self.rows.entry(who.to_string()).or_default();
        let (times, size) = row.and(Past { asked, answer });
        if times != TELL_AT && times != END_AT {
            return Step::Nothing;
        }
        let helper = !who.is_empty();
        let (things, what) = row.circle(times, size);
        match (times, things) {
            (TELL_AT, 1) => Step::Tell(what, helper),
            (TELL_AT, _) => Step::TellCircle(things, what, helper),
            _ => Step::End(format!(
                "{} asked for {} and got the same {} each time, so Workroom stopped it: {what}",
                if helper {
                    "A helper of the agent"
                } else {
                    "The agent"
                },
                the_same(things, END_AT),
                answers(things)
            )),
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
            Step::Tell(what, helper) => self.tell_it_goes_round(live, ctx, 1, &what, helper),
            Step::TellCircle(things, what, helper) => {
                self.tell_it_goes_round(live, ctx, things, &what, helper)
            }
            Step::End(why) => {
                if end.error.is_none() && self.end_by_workroom(live, ctx.turn_id, &why, "") {
                    end.error = Some(why);
                }
            }
        }
    }

    /// Tell the agent in the turn, the way a person's message goes into one. It is no message that begins the count
    /// anew. A program that takes no words during a turn is told nothing.
    fn tell_it_goes_round(
        &self,
        live: &Live,
        ctx: &TurnCtx,
        things: usize,
        what: &str,
        helper: bool,
    ) {
        if lock(&live.steerable).is_none() {
            return;
        }
        let (same, answers) = (the_same(things, TELL_AT), answers(things));
        let was = if things == 1 { "was" } else { "were" };
        let who = if helper {
            "A helper agent of yours"
        } else {
            "You"
        };
        let text = format!(
            "[Workroom] {who} asked for {same}, and the {answers} {was} the same each time: \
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
            "Workroom told the agent that {who} asked for {same} and got the same {answers} each time: {what}"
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
            Step::End("The agent asked for the same thing 100 times in a row and got the same answer each time, so Workroom stopped it: Bash: ls".into())
        );
    }

    #[test]
    fn whatever_is_not_the_same_begins_anew() {
        let others: [fn(&mut Turn); 5] = [
            |t| {
                t.claude("", "Bash", json!({"command": "pwd"}), json!("a"), 10);
            },
            |t| {
                t.claude("", "Bash", json!({"command": "ls"}), json!("b"), 10);
            },
            |t| {
                t.claude("", "Grep", json!({"command": "ls"}), json!("a"), 10);
            },
            // It took its time: the clock is from the call to its answer.
            |t| {
                t.claude("", "Bash", json!({"command": "ls"}), json!("a"), 3000);
            },
            |t| t.messages += 1,
        ];
        for (n, other) in others.into_iter().enumerate() {
            let mut t = Turn::new();
            assert!(t.same(19).is_empty());
            other(&mut t);
            assert_eq!(at(&t.same(25)), [20], "{n}");
        }
        // Slow calls alone never come to anything.
        let mut t = Turn::new();
        let slow =
            |t: &mut Turn, _| t.claude("", "Bash", json!({"command": "ls"}), json!("a"), 3000);
        assert!(t.many(300, slow).is_empty());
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
    }

    /// Bash asked for `cat FILE`, and quickly answered with `answer`.
    fn bash(t: &mut Turn, who: &str, file: &str, answer: &str) -> Step {
        let input = json!({"command": format!("cat {file}")});
        t.claude(who, "Bash", input, json!(answer), 10)
    }

    /// The `n`th call of a walk round `circle`, answered with its own name.
    fn walk(t: &mut Turn, circle: &[&str], n: usize) -> Step {
        let command = circle[(n - 1) % circle.len()];
        bash(t, "", command, command)
    }

    #[test]
    fn a_circle_of_up_to_4_calls_is_told_once_at_20_and_ended_at_100() {
        // The last is of 3 calls that ask for 2 things.
        for (circle, things) in [
            (&["a", "b"][..], 2),
            (&["a", "b", "c"], 3),
            (&["a", "b", "c", "d"], 4),
            (&["a", "a", "b"], 2),
        ] {
            let mut t = Turn::new();
            let named: Vec<String> = circle.iter().map(|c| format!("Bash: cat {c}")).collect();
            let named = named.join(", then ");
            let why = format!("The agent asked for the same {things} things in turn 100 times and got the same answers each time, so Workroom stopped it: {named}");
            assert_eq!(
                t.many(150, |t, n| walk(t, circle, n)),
                [
                    (20, Step::TellCircle(things, named, false)),
                    (100, Step::End(why))
                ]
            );
        }
        let mut t = Turn::new();
        let five = ["a", "b", "c", "d", "e"];
        assert!(t.many(300, |t, n| walk(t, &five, n)).is_empty());
    }

    #[test]
    fn what_is_not_the_circles_next_call_begins_it_anew() {
        let others: [fn(&mut Turn); 5] = [
            |t| {
                bash(t, "", "c", "c");
            },
            // The circle's own, out of its turn.
            |t| {
                bash(t, "", "b", "b");
            },
            |t| {
                bash(t, "", "a", "other");
            },
            |t| {
                t.claude("", "Bash", json!({"command": "cat a"}), json!("a"), 3000);
            },
            |t| t.messages += 1,
        ];
        for (n, other) in others.into_iter().enumerate() {
            let mut t = Turn::new();
            // 18 calls, 9 rounds: the next would be `a`.
            assert!(t.many(18, |t, n| walk(t, &["a", "b"], n)).is_empty());
            other(&mut t);
            // After its own `b` the new circle begins with that one.
            let first = if n == 1 { 19 } else { 20 };
            let said = t.many(25, |t, n| walk(t, &["a", "b"], n));
            assert_eq!(at(&said), [first], "{n}");
        }
    }

    #[test]
    fn work_that_only_looks_like_a_circle_is_none() {
        let never = |what: &str, one: fn(&mut Turn, usize) -> Step| {
            assert!(Turn::new().many(300, one).is_empty(), "{what}");
        };
        never("four files, then four others", |t, n| {
            let file = n.to_string();
            bash(t, "", &file, &file)
        });
        never("one comes back, the others never do", |t, n| {
            let command = if n % 2 == 1 { 0 } else { n }.to_string();
            bash(t, "", &command, "same")
        });
        never("a check whose answer has a time in it", |t, n| {
            let answer = if n % 2 == 1 { 0 } else { n }.to_string();
            bash(t, "", ["check", "write"][n % 2], &answer)
        });
        // Each answer comes back, but only every second time.
        never("a check that fails and passes in turn", |t, n| {
            let answer = ["fails", "written", "passes", "written"][n % 4];
            bash(t, "", ["check", "write"][n % 2], answer)
        });
        never("a look, then a sleep", |t, n| {
            let (command, ms) = [("sleep 5", 5000), ("look", 10)][n % 2];
            t.claude("", "Bash", json!({"command": command}), json!(""), ms)
        });
    }

    #[test]
    fn a_helpers_circle_is_its_own() {
        // The agent and its helper by turns, each walking a, b.
        let both = |t: &mut Turn, n: usize| {
            let command = ["a", "b"][(n - 1) / 2 % 2];
            bash(t, ["", "helper"][n % 2], command, command)
        };
        let said = Turn::new().many(200, both);
        assert_eq!(at(&said), [39, 40, 199, 200]);
        let named = "Bash: cat a, then Bash: cat b".to_string();
        assert_eq!(said[0].1, Step::TellCircle(2, named, true));
    }

    #[test]
    fn long_calls_of_a_circle_are_each_cut() {
        let long = ["a", "b", "c", "d"].map(|c| format!("{c} {}", "x".repeat(5000)));
        let circle = long.each_ref().map(String::as_str);
        let said = Turn::new().many(20, |t, n| walk(t, &circle, n));
        let Some((20, Step::TellCircle(4, named, false))) = said.first() else {
            panic!("{said:?}");
        };
        let names: Vec<&str> = named.split(", then ").collect();
        assert_eq!(names.len(), 4);
        for (name, first) in names.iter().zip(["a", "b", "c", "d"]) {
            assert!(name.starts_with(&format!("Bash: cat {first} x")), "{name}");
            // The cut says how much it left out.
            assert!(name.len() <= NAMED + 40, "{name}");
        }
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
