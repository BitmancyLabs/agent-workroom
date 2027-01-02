//! What a searching program answers: an agent program that makes one web search with an account of the person's, for an
//! agent that has no search of its own. From the lines it writes, [`Reading`] says what happened, one [`Step`] after the
//! other. Nothing in this file starts a program, opens a connection or writes to the database.
//!
//! - `claude.rs`: one program's lines, read into what every program can say ([`Said`]). A second program is a second
//!   [`Program`]; the rules are here, once for all.
//! - `answer.rs`: the results and the summary, held to their limits and cleaned.
//! - `may.rs`: whether an account may search now, and the whole of one search.
//! - `run.rs`: the program in its sandbox, from its start to its end.
//!
//! The search is allowed only when the program has shown that it has its web search and nothing else, and has said that
//! the account is not on paid extra use: until both are said, its question waits. Whoever runs the program holds the
//! time.
//!
//! Area: Project setup.

mod answer;
#[cfg(test)]
mod choose_tests;
mod claude;
mod may;
mod run;

use super::rest::Limit;
use super::*;
use crate::budgets::Reported;
use answer::Answer;
pub(super) use may::Search;
pub(crate) use may::{check_account_id, check_search_setting, name_in};
pub(super) use run::{MakesRoom, Room};

/// The longest line read, and the most of a program's whole output. A real answer is about 10 kB in all.
const MOST_LINE: usize = 512 << 10;
const MOST_OUTPUT: usize = 4 << 20;

// Why a search came to nothing, in words for the agent and the person.
const NOT_SAFE: &str =
    "The search was stopped: the program did not show that it has its web search and nothing else";
const EXTRA_USE: &str = "The search was stopped: the account is on paid extra use";
const AT_LIMIT: &str = "The search was stopped: the account has reached its usage limit";
const UNREAD: &str = "The search was stopped: what the program wrote could not be read";
const FAILED: &str = "The search failed: the program gave no list of results";
const UNASKED: &str = "The search was stopped: the program searched without being allowed to";
const OTHER_WORDS: &str = "The search was stopped: the program searched for other words";
const UNKNOWN_ASK: &str =
    "The search was stopped: the program asked for something Workroom does not know";
const TOO_MUCH: &str = "The search was stopped: the program wrote more than a search needs";
const ENDED: &str = "The program ended before it gave the results of a search";
/// What the program is told of anything but the one search.
const ONE_SEARCH: &str = "Only one web search is made here, and nothing else.";

/// A program that can search: how its lines are read, and how it is answered.
trait Program: Sync {
    /// The words after the program that start it with its web search and nothing else.
    fn args(&self) -> &'static [&'static str];
    /// The first line written to it: a fixed sentence, which never holds a word of the agent's.
    fn first(&self) -> Value;
    /// The line that asks what it used until now.
    fn so_far(&self) -> Value;
    /// The line that ends its work, so that it says what it used in all.
    fn enough(&self) -> Value;
    /// What a line says; none when it is nothing a search needs to know.
    fn said(&self, line: &Value) -> Option<Said>;
    /// The line that allows a request with these words as the whole of its input, or refuses it and says why.
    fn reply(&self, request: &str, words: Result<&str, &str>) -> Value;
}

/// What one line of a program says, in Workroom's terms.
enum Said {
    /// What it can do.
    Has {
        only_search: bool,
    },
    Plan(Plan),
    /// It asks to use a tool.
    Asks {
        request: String,
        call: String,
        search: bool,
    },
    /// It asks for something that is no tool and is not known, and waits for the answer.
    AsksUnknown,
    /// What came of a tool it used, or why there is nothing.
    Answered {
        call: String,
        found: Result<Answer, &'static str>,
    },
    /// What it used until now.
    SoFar(Reported),
    /// Its last word: what it used.
    Used(Reported),
    /// It should say one of these, in a shape that is not known.
    Unread,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Stands {
    Free,
    Near,
    Full,
}

/// What a program says of its account's plan.
#[derive(Debug, Clone, PartialEq)]
struct Plan {
    /// Is it on paid extra use? None: not said, which is never a no.
    extra: Option<bool>,
    stands: Stands,
    /// The limit it speaks of, and when that starts anew.
    limit: Limit,
}

/// What happened, for whoever runs the program.
#[derive(Debug, Clone, PartialEq)]
enum Step {
    /// It has its web search and nothing else.
    Ready,
    Plan(Plan),
    /// A line to write to the program.
    Write(Value),
    /// The answer is there: the program is needed for nothing but to say its use.
    Found(Answer),
    /// There will be no answer, and why: the program is to be stopped.
    Stop(&'static str),
    /// It waits for an answer that it will not get: it is to be ended at once, also when the search's answer is there.
    Stuck,
    SoFar(Reported),
    /// What it used, said once in every reading. Without numbers when it ended before it said them.
    Used(Reported),
}

/// One run of a program, read line by line.
struct Reading<'a> {
    program: &'a dyn Program,
    /// The agent's words: all that may be searched.
    words: &'a str,
    read: usize,
    ready: bool,
    /// The program said that the account is not on paid extra use.
    unpaid: bool,
    /// The question that waits for these two: its request, and the call it is for.
    held: Option<(String, String)>,
    /// The one call that was allowed.
    allowed: Option<String>,
    /// There was an answer, or there will be none.
    done: bool,
    used: bool,
    over: bool,
}

impl<'a> Reading<'a> {
    fn new(program: &'a dyn Program, words: &'a str) -> Reading<'a> {
        Reading {
            program,
            words,
            read: 0,
            ready: false,
            unpaid: false,
            held: None,
            allowed: None,
            done: false,
            used: false,
            over: false,
        }
    }

    /// Read the program's next line, and say what happened; none once its output is over, or no more of it is read.
    fn next(&mut self, from: &mut impl BufRead) -> Option<Vec<Step>> {
        if self.over {
            return None;
        }
        let mut line = Vec::new();
        Some(
            match read_line(from, &mut line, MOST_LINE.min(MOST_OUTPUT - self.read)) {
                Line::Read if line.ends_with(b"\n") => {
                    self.read += line.len();
                    self.line(&line)
                }
                Line::TooLong => self.end(TOO_MUCH),
                // A line without its end was cut: it is not read.
                Line::Read | Line::End => self.end(ENDED),
            },
        )
    }

    fn line(&mut self, line: &[u8]) -> Vec<Step> {
        let said = match serde_json::from_slice(line) {
            Ok(line) => self.program.said(&line),
            Err(_) => Some(Said::Unread),
        };
        match said {
            None => Vec::new(),
            Some(Said::Has { only_search: false }) => self.stop(NOT_SAFE),
            Some(Said::Has { only_search: true }) => {
                let first = !std::mem::replace(&mut self.ready, true);
                let mut steps = Vec::new();
                if first && !self.done {
                    steps.push(Step::Ready);
                }
                steps.extend(self.allow());
                steps
            }
            Some(Said::Plan(plan)) => {
                self.unpaid |= plan.extra == Some(false);
                let next = match (plan.extra, plan.stands) {
                    (Some(true), _) => self.stop(EXTRA_USE),
                    (_, Stands::Full) => self.stop(AT_LIMIT),
                    _ => self.allow(),
                };
                [vec![Step::Plan(plan)], next].concat()
            }
            Some(Said::Asks {
                request,
                call,
                search,
            }) => {
                if !search || self.done || self.held.is_some() || self.allowed.is_some() {
                    return vec![Step::Write(self.program.reply(&request, Err(ONE_SEARCH)))];
                }
                self.held = Some((request, call));
                self.allow()
            }
            Some(Said::AsksUnknown) => [self.stop(UNKNOWN_ASK), vec![Step::Stuck]].concat(),
            Some(Said::Answered { call, found }) => self.answered(&call, found),
            Some(Said::SoFar(used)) => vec![Step::SoFar(used)],
            Some(Said::Used(used)) => {
                let mut steps = self.stop(ENDED);
                if !std::mem::replace(&mut self.used, true) {
                    steps.push(Step::Used(used));
                }
                steps
            }
            Some(Said::Unread) => self.stop(if self.ready { UNREAD } else { NOT_SAFE }),
        }
    }

    /// Allow the search that waits, once all is said that it waits for.
    fn allow(&mut self) -> Vec<Step> {
        if !self.ready || !self.unpaid {
            return Vec::new();
        }
        let Some((request, call)) = self.held.take() else {
            return Vec::new();
        };
        self.allowed = Some(call);
        vec![Step::Write(self.program.reply(&request, Ok(self.words)))]
    }

    fn answered(&mut self, call: &str, found: Result<Answer, &'static str>) -> Vec<Step> {
        let allowed = self.allowed.as_deref() == Some(call);
        match found {
            _ if self.done => Vec::new(),
            // What comes of a call that was refused.
            Err(_) if !allowed => Vec::new(),
            Err(why) => self.stop(why),
            Ok(_) if !allowed => self.stop(UNASKED),
            Ok(answer) if answer.words != self.words => self.stop(OTHER_WORDS),
            Ok(answer) => {
                self.done = true;
                vec![Step::Found(answer.checked())]
            }
        }
    }

    /// There will be no answer. Nothing happens when there is one already, or when this was said.
    fn stop(&mut self, why: &'static str) -> Vec<Step> {
        if std::mem::replace(&mut self.done, true) {
            return Vec::new();
        }
        let held = self.held.take();
        let refused = held.map(|(request, _)| Step::Write(self.program.reply(&request, Err(why))));
        refused.into_iter().chain([Step::Stop(why)]).collect()
    }

    /// No more is read.
    fn end(&mut self, why: &'static str) -> Vec<Step> {
        self.over = true;
        self.held = None;
        let mut steps = self.stop(why);
        if !self.used {
            let unsaid = match why {
                TOO_MUCH => {
                    "Workroom stopped reading what the program wrote before it said what it used"
                }
                _ => "the program did not say what it used before its output ended",
            };
            steps.push(Step::Used(Reported {
                no_cost: unsaid.into(),
                no_tokens: unsaid.into(),
                ..Reported::default()
            }));
        }
        steps
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A made-up second program: other names, another order, and all it has to say in few words.
    struct Finder;

    impl Program for Finder {
        fn args(&self) -> &'static [&'static str] {
            &[]
        }
        fn first(&self) -> Value {
            Value::Null
        }
        fn so_far(&self) -> Value {
            Value::Null
        }
        fn enough(&self) -> Value {
            Value::Null
        }

        fn said(&self, line: &Value) -> Option<Said> {
            let text = |key: &str| line[key].as_str().unwrap_or("").to_string();
            Some(match line["now"].as_str()? {
                "tools" => Said::Has {
                    only_search: line["all"] == json!(["find"]),
                },
                "money" => Said::Plan(Plan {
                    extra: line["paid"].as_bool(),
                    stands: Stands::Free,
                    limit: Limit {
                        kind: String::new(),
                        until: None,
                    },
                }),
                "may I" => Said::Asks {
                    request: text("n"),
                    call: text("n"),
                    search: line["tool"] == "find",
                },
                "found" => Said::Answered {
                    call: text("n"),
                    found: Ok(Answer {
                        words: text("words"),
                        hits: vec![answer::Hit {
                            title: text("title"),
                            address: text("at"),
                            text: Some(text("text")),
                        }],
                        summary: String::new(),
                    }),
                },
                _ => return None,
            })
        }

        fn reply(&self, request: &str, words: Result<&str, &str>) -> Value {
            json!({"n": request, "yes": words.ok(), "no": words.err()})
        }
    }

    fn all(lines: &str) -> Vec<Step> {
        let (mut reading, mut from) = (Reading::new(&Finder, "tides"), lines.as_bytes());
        std::iter::from_fn(|| reading.next(&mut from))
            .flatten()
            .collect()
    }

    #[test]
    fn a_second_program_fits_and_its_question_waits_until_all_is_said() {
        let steps = all(r#"{"now":"may I","n":"7","tool":"find"}
{"now":"money"}
{"now":"tools","all":["find"]}
{"now":"money","paid":false}
{"now":"found","n":"7","words":"tides","title":"Tides","at":"https://a.example/","text":"High at 9."}
"#);
        // Not said yet, then ready, and only then a no to paid use: the question is answered last.
        assert!(matches!(steps[0], Step::Plan(Plan { extra: None, .. })));
        assert_eq!(steps[1], Step::Ready);
        assert!(matches!(steps[2], Step::Plan(_)));
        let yes = json!({"n": "7", "yes": "tides", "no": null});
        assert_eq!(steps[3], Step::Write(yes));
        let Step::Found(answer) = &steps[4] else {
            panic!("{steps:?}")
        };
        assert_eq!(
            answer.listed(8),
            "Title: Tides\nURL: https://a.example/\nHigh at 9."
        );
        assert!(matches!(&steps[5..], [Step::Used(u)] if u.cost_usd.is_none()));
    }

    #[test]
    fn a_program_that_is_not_shown_to_be_safe_or_searches_unasked_is_stopped() {
        let ready = r#"{"now":"tools","all":["find"]}"#;
        for (lines, why) in [
            ("warning: old version\n".to_string(), NOT_SAFE),
            (format!("{ready}\n[1, 2\n"), UNREAD),
            (
                format!("{ready}\n{{\"now\":\"found\",\"n\":\"7\"}}\n"),
                UNASKED,
            ),
            (format!("{ready}\n"), ENDED),
        ] {
            let steps = all(&lines);
            assert!(steps.contains(&Step::Stop(why)), "{lines}: {steps:?}");
        }
    }

    #[test]
    fn a_program_that_writes_without_end_is_stopped() {
        // One line with no end, and lines that never end: of neither is more read than the most.
        for (piece, most) in [("x", MOST_LINE), ("{}\n", MOST_OUTPUT)] {
            let mut from = BufReader::new(Forever(piece.as_bytes(), 0));
            let mut reading = Reading::new(&Finder, "tides");
            let steps: Vec<Step> = std::iter::from_fn(|| reading.next(&mut from))
                .flatten()
                .collect();
            assert!(
                matches!(steps[..], [Step::Stop(TOO_MUCH), Step::Used(_)]),
                "{steps:?}"
            );
            assert!(from.get_ref().1 <= most + (16 << 10));
        }
    }

    /// The same bytes again and again, and how many were read.
    struct Forever<'a>(&'a [u8], usize);

    impl Read for Forever<'_> {
        fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
            for b in buf.iter_mut() {
                *b = self.0[self.1 % self.0.len()];
                self.1 += 1;
            }
            Ok(buf.len())
        }
    }
}
