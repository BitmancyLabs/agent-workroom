//! What one turn used, worked out as it goes by.
//!
//! An agent program says a running total, not what one turn used: Claude Code's `total_cost_usd` and `modelUsage`, an
//! ACP agent's `cost`. The turn's own is that total less where the total stood when the turn began, and where it stood
//! is the program's to say. Measured with Claude Code 2.1.354: a program started anew with `--resume` begins from the
//! total it last wrote down, which it does only when it ends by itself. After a program that was ended for it (a stop,
//! a restart, one kept ready and then dropped) it begins from nothing, or from an older total. So Workroom asks it at
//! the start of each turn, and asks again as the turn's calls go by, so that a turn cut midway has its use too.
//!
//! What the program says mid-turn is text for a person, with rounded numbers. Beside it stands what Workroom saw
//! itself: the `usage` of each message, whose numbers read are exact and whose number written is only the first few
//! (the program sends the message before its end is counted), and none of a helper agent's last message. Each number
//! of the two that is larger is the one nearer to what was used: neither can be more than was, but for the rounding.

use std::collections::HashSet;

use super::*;

/// The key of a `usage_update`'s `_meta` under which Workroom's own program for a model alone (`chat_agent.rs`) says
/// what one request to its model used, in the names of Claude Code's `usage`.
pub const ASK_USED: &str = "workroom/ask-used";

/// A program's running total, as far as it says one.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Total {
    pub cost: Option<f64>,
    pub tokens: Option<Tokens>,
}

impl Total {
    /// From a `result` message of Claude Code: `modelUsage` holds every model's tokens, helper agents' and the
    /// conversation's own summarising with them.
    pub fn of_result(v: &Value) -> Total {
        let mut tokens: Option<Tokens> = None;
        for m in v["modelUsage"].as_object().into_iter().flatten() {
            let n = |key: &str| m.1[key].as_i64().unwrap_or(0).max(0);
            if m.1["inputTokens"].is_i64() {
                tokens = Some(tokens.unwrap_or_default().plus(Tokens {
                    input: n("inputTokens"),
                    output: n("outputTokens"),
                    cache_read: n("cacheReadInputTokens"),
                    cache_write: n("cacheCreationInputTokens"),
                }));
            }
        }
        Total {
            cost: v["total_cost_usd"].as_f64(),
            tokens,
        }
    }

    /// From Claude Code's answer to `get_session_cost`, which is the text its `/cost` shows:
    ///
    ///   Estimated cost:        $0.0522
    ///   Usage by model:
    ///        claude-opus-5-6:  300 input, 1.5k output, 30.0k cache read, 3.0k cache write ($0.0522)
    ///
    /// None when it names no cost: other words are not guessed at.
    pub fn of_words(text: &str) -> Option<Total> {
        let mut said = Total::default();
        for line in text.lines() {
            if said.cost.is_none() && line.to_ascii_lowercase().contains("cost:") {
                let amount = line.split_once('$').map_or("", |(_, a)| a.trim());
                said.cost = number(amount);
            } else if line.contains(" input, ") {
                let counts = line.rsplit_once(": ").map_or(line, |(_, c)| c);
                let mut t = Tokens::default();
                for part in counts.split(", ") {
                    let (n, what) = part.trim().split_once(' ').unwrap_or_default();
                    let n = number(n).unwrap_or(0.0).round() as i64;
                    match what.split(" (").next().unwrap_or("") {
                        "input" => t.input = n,
                        "output" => t.output = n,
                        "cache read" => t.cache_read = n,
                        "cache write" => t.cache_write = n,
                        _ => {}
                    }
                }
                said.tokens = Some(said.tokens.unwrap_or_default().plus(t));
            }
        }
        said.cost.map(|_| said)
    }

    /// As the session keeps it between turns (`sessions.agent_cost`): the cost, then the four counts where known. An
    /// earlier version kept the cost alone.
    pub fn text(&self) -> String {
        let mut out = self.cost.map_or("-".to_string(), |c| c.to_string());
        if let Some(t) = self.tokens {
            out.push_str(&format!(
                " {} {} {} {}",
                t.input, t.output, t.cache_read, t.cache_write
            ));
        }
        out
    }

    pub fn read(text: &str) -> Total {
        let mut words = text.split_whitespace();
        let cost = words.next().and_then(|c| c.parse().ok());
        let counts: Vec<i64> = words.map_while(|n| n.parse().ok()).collect();
        let tokens = match counts[..] {
            [input, output, cache_read, cache_write] => Some(Tokens {
                input,
                output,
                cache_read,
                cache_write,
            }),
            _ => None,
        };
        Total { cost, tokens }
    }
}

/// `1,234.5`, `1.5k`, `49.4m` or `1.2b` as a number.
fn number(text: &str) -> Option<f64> {
    let text = text.replace(',', "").to_ascii_lowercase();
    let (digits, times) = match text.chars().last()? {
        'k' => (&text[..text.len() - 1], 1e3),
        'm' => (&text[..text.len() - 1], 1e6),
        'b' => (&text[..text.len() - 1], 1e9),
        _ => (&text[..], 1.0),
    };
    let n: f64 = digits.parse().ok()?;
    (n.is_finite() && n >= 0.0).then_some(n * times)
}

/// Whether a cost said in words is this exact one: the words have four places up to half a dollar and two above it.
fn same_cost(words: f64, exact: f64) -> bool {
    let step = if exact < 0.4999 { 0.0001 } else { 0.01 };
    (words - exact).abs() <= step * 0.501
}

/// What one turn used, as far as it is known now.
#[derive(Debug, Default)]
pub struct Count {
    /// Where the conversation's total stood when its last turn was over, as Workroom kept it.
    known: Total,
    /// Where the program itself said its total stands as the turn begins. None: it did not say.
    start: Option<Total>,
    /// The newest total it said.
    now: Option<Total>,
    /// What the messages of this turn said they used, each counted once by its id.
    calls: Option<Tokens>,
    seen: HashSet<String>,
    /// What the turn's answers (its `result` messages) said they used. Some also for an answer without a number.
    answers: Option<Option<Tokens>>,
}

impl Count {
    pub fn new(known: Total) -> Count {
        Count {
            known,
            ..Count::default()
        }
    }

    /// The program said where its total stands as the turn begins. Where that is the total Workroom kept, the kept one
    /// is used: it is not rounded.
    pub fn starts_at(&mut self, said: Total) {
        let kept = match (said.cost, self.known.cost) {
            (Some(a), Some(b)) => same_cost(a, b),
            _ => false,
        };
        self.start = Some(match said.cost {
            _ if kept => self.known,
            Some(0.0) => Total {
                cost: Some(0.0),
                tokens: Some(Tokens::default()),
            },
            _ => said,
        });
    }

    /// The program said its total within the turn. A total only grows while a program runs.
    pub fn stands_at(&mut self, said: Total) {
        let was = self.now.unwrap_or_default();
        self.now = Some(Total {
            cost: more(was.cost, said.cost, f64::max),
            tokens: more(was.tokens, said.tokens, Tokens::most),
        });
    }

    /// A message of the model's went by, a helper agent's too. It comes in several lines, one for each part, each with
    /// the same numbers. True the first time.
    pub fn call(&mut self, id: &str, usage: &Value) -> bool {
        let Some(t) = Tokens::of_claude(usage) else {
            return false;
        };
        if id.is_empty() || !self.seen.insert(id.to_string()) {
            return false;
        }
        self.calls = Some(self.calls.unwrap_or_default().plus(t));
        true
    }

    /// The program said what some more of the turn used, by itself and not as a total.
    pub fn used_more(&mut self, t: Tokens) {
        self.calls = Some(self.calls.unwrap_or_default().plus(t));
    }

    /// An answer to the turn's prompt: its exact total, and its own tokens (its `usage` is of that one answer, so
    /// several add up). In the same program the total cannot be below what it said before: one that is belongs to an
    /// error's message with no numbers in it, and [`Count::stands_at`] keeps the larger.
    pub fn answered(&mut self, result: &Value) {
        let said = Total::of_result(result);
        // Exact now: the rounded one said before it may stand a little above.
        if let (Some(exact), Some(was)) = (said.cost, self.now.and_then(|n| n.cost)) {
            if same_cost(was, exact) {
                self.now = None;
            }
        }
        self.stands_at(said);
        let own = Tokens::of_claude(&result["usage"]);
        self.answers = Some(more(self.answers.flatten(), own, Tokens::plus));
    }

    /// The total to keep for the conversation's next turn: the last exact one. A program that says where it starts says
    /// its total in rounded words until it answers, and those are not kept; one that does not (an ACP agent) says it
    /// exactly each time.
    pub fn to_keep(&self) -> Option<Total> {
        let exact = self.answers.is_some() || self.start.is_none();
        self.now.filter(|n| exact && n.cost.is_some())
    }

    /// Where the total stood before the turn: as the program said, else as Workroom kept it, unless what came since
    /// shows that the program did not go on from there.
    fn before(&self) -> Total {
        if let Some(start) = self.start {
            return start;
        }
        let now = self.now.unwrap_or_default();
        let seen = self.answers.flatten().or(self.calls).unwrap_or_default();
        let went_on = match (now.tokens, self.known.tokens) {
            (Some(now), Some(known)) => now.covers(known.plus(seen)),
            _ => now.cost >= self.known.cost,
        };
        if went_on {
            self.known
        } else {
            Total::default()
        }
    }

    /// What the turn used until now: a cost and tokens, each none when nothing says it. A turn that was not answered
    /// and of which nothing was counted yet is not known, not 0: its first call was under way.
    pub fn used(&self) -> (Option<f64>, Option<Tokens>) {
        let (now, before) = (self.now.unwrap_or_default(), self.before());
        let cost = now.cost.map(|now| match before.cost {
            Some(before) if now >= before => now - before,
            _ => now,
        });
        let added = now.tokens.map(|now| match before.tokens {
            Some(before) if now.covers(before) => now.less(before),
            // The kept total has no tokens (an earlier version's), so what was added cannot be told from it.
            None if before.cost.is_some_and(|c| c > 0.0) => Tokens::default(),
            _ => now,
        });
        let seen = more(self.calls, self.answers.flatten(), Tokens::most);
        let tokens = more(added.filter(|t| t.sum() > 0), seen, Tokens::most);
        if self.answers.is_some() {
            return (cost, tokens);
        }
        (cost.filter(|c| *c > 0.0), tokens.filter(|t| t.sum() > 0))
    }
}

fn more<T: Copy>(a: Option<T>, b: Option<T>, both: impl Fn(T, T) -> T) -> Option<T> {
    match (a, b) {
        (Some(a), Some(b)) => Some(both(a, b)),
        (a, b) => a.or(b),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(input: i64, output: i64, cache_read: i64, cache_write: i64) -> Tokens {
        Tokens {
            input,
            output,
            cache_read,
            cache_write,
        }
    }

    /// One call as measured: 100 read fresh, 500 written, 10,000 from the cache, 1,000 to it; $0.0174.
    fn result(cost: f64, calls_in_all: i64, calls_in_turn: i64) -> Value {
        let (a, b) = (calls_in_all, calls_in_turn);
        json!({"type": "result", "total_cost_usd": cost,
            "usage": {"input_tokens": 100 * b, "output_tokens": 500 * b, "cache_read_input_tokens": 10_000 * b,
                "cache_creation_input_tokens": 1000 * b},
            "modelUsage": {"m": {"inputTokens": 100 * a, "outputTokens": 500 * a, "cacheReadInputTokens": 10_000 * a,
                "cacheCreationInputTokens": 1000 * a, "costUSD": cost}}})
    }

    fn words(cost: &str, counts: &str) -> Total {
        Total::of_words(&format!(
            "Estimated cost:        ${cost}\nTotal duration (API):  0s\nTotal duration (wall): 1s\nTotal code \
             changes:    0 lines added, 0 lines removed\n{counts}"
        ))
        .unwrap()
    }

    const NONE: &str = "Usage:                 0 input, 0 output, 0 cache read, 0 cache write";

    fn near(a: Option<f64>, b: f64) -> bool {
        a.is_some_and(|a| (a - b).abs() < 1e-9)
    }

    #[test]
    fn the_programs_words_for_its_total_are_read_and_others_are_not_guessed_at() {
        assert_eq!(
            words("0.0000", NONE),
            Total {
                cost: Some(0.0),
                tokens: Some(t(0, 0, 0, 0))
            }
        );
        // Seen in a real run, two models here; the cache's line names no counts.
        let said = words(
            "1,021.24",
            "Usage by model:\n     claude-opus-5-6:  5.4k input, 219.8k output, 49.4m cache read, 1.4m cache write ($21.24)\n     \
             a-small:one:  7 input, 8 output, 0 cache read, 0 cache write, 2 web search ($0.0001)\nPrompt cache (main):   2 requests \
             · 97% of input tokens from cache · no misses",
        );
        assert_eq!(said.cost, Some(1021.24));
        assert_eq!(said.tokens, Some(t(5407, 219_808, 49_400_000, 1_400_000)));
        assert_eq!(Total::of_words("Your plan covers this."), None);
        assert_eq!(Total::of_words("Estimated cost: a little"), None);
        assert_eq!(Total::of_words(""), None);
    }

    #[test]
    fn a_kept_total_is_read_back_and_an_earlier_versions_too() {
        for total in [
            Total {
                cost: Some(2.07),
                tokens: Some(t(1, 2, 3, 4)),
            },
            Total {
                cost: Some(0.33),
                tokens: None,
            },
            Total::default(),
        ] {
            assert_eq!(Total::read(&total.text()), total);
        }
        assert_eq!(Total::read("0.33").cost, Some(0.33));
        assert_eq!(Total::read(""), Total::default());
    }

    #[test]
    fn a_turn_is_counted_from_where_the_program_says_its_total_stands() {
        let known = Total::of_result(&result(0.0696, 4, 1));
        // It went on from there: the turn's own is what was added, to the last digit.
        let mut c = Count::new(known);
        c.starts_at(words("0.0696", "Usage by model:\n  m:  400 input, 2.0k output, 40.0k cache read, 4.0k cache write ($0.0696)"));
        c.answered(&result(0.087, 5, 1));
        assert!(near(c.used().0, 0.0174), "{:?}", c.used());
        assert_eq!(c.used().1, Some(t(100, 500, 10_000, 1000)));
        // Started anew from nothing, with a total that has passed the kept one meanwhile: counted in full.
        let mut c = Count::new(Total {
            cost: Some(2.07),
            tokens: Some(t(10, 10, 10, 10)),
        });
        c.starts_at(words("0.0000", NONE));
        c.answered(&result(2.56, 9, 9));
        assert!(near(c.used().0, 2.56), "{:?}", c.used());
        assert_eq!(c.used().1, Some(t(900, 4500, 90_000, 9000)));
        // Started anew from an older total than the last: from there.
        let mut c = Count::new(known);
        c.starts_at(words("0.0174", "Usage by model:\n  m:  100 input, 500 output, 10.0k cache read, 1.0k cache write ($0.0174)"));
        c.answered(&result(0.087, 5, 4));
        assert!(near(c.used().0, 0.0696), "{:?}", c.used());
        assert_eq!(c.used().1, Some(t(400, 2000, 40_000, 4000)));
    }

    #[test]
    fn a_turn_cut_midway_has_what_was_counted_until_then() {
        let usage = json!({"input_tokens": 100, "output_tokens": 1, "cache_read_input_tokens": 10_000,
            "cache_creation_input_tokens": 1000});
        let mut c = Count::new(Total::default());
        c.starts_at(words("0.0000", NONE));
        // Nothing was counted: not known, which is not 0.
        assert_eq!(c.used(), (None, None));
        assert!(c.call("a", &usage));
        assert!(!c.call("a", &usage), "its next part is the same message");
        assert!(!c.call("", &usage) && !c.call("b", &Value::Null));
        // The message alone: what it read is known, its cost is not.
        assert_eq!(c.used(), (None, Some(t(100, 1, 10_000, 1000))));
        c.stands_at(words("0.0522", "Usage by model:\n  m:  300 input, 1.5k output, 30.0k cache read, 3.0k cache write ($0.0522)"));
        assert!(near(c.used().0, 0.0522));
        assert_eq!(c.used().1, Some(t(300, 1500, 30_000, 3000)));
        assert_eq!(c.to_keep(), None, "no answer said an exact total");
    }

    #[test]
    fn a_program_that_does_not_say_where_it_starts_is_found_out_by_its_tokens() {
        let known = Total::of_result(&result(2.07, 4, 1));
        // 2.56 in all with 5 calls, of which the turn made all 5: it began from nothing, though 2.56 is above 2.07.
        let mut c = Count::new(known);
        c.answered(&result(2.56, 5, 5));
        assert!(near(c.used().0, 2.56), "{:?}", c.used());
        // 5 calls, of which the turn made 1: it went on.
        let mut c = Count::new(known);
        c.answered(&result(2.56, 5, 1));
        assert!(near(c.used().0, 0.49), "{:?}", c.used());
        // With no tokens to go by: a total below the kept one is a program that counts from nothing.
        for (known, now, own) in [(0.33, 0.40, 0.07), (0.0, 0.33, 0.33), (0.33, 0.05, 0.05)] {
            let mut c = Count::new(Total {
                cost: Some(known),
                tokens: None,
            });
            c.answered(&json!({"total_cost_usd": now}));
            assert!(near(c.used().0, own), "{known} {now}: {:?}", c.used());
        }
    }

    #[test]
    fn answers_add_up_helpers_are_counted_and_a_cost_of_0_that_was_said_is_0() {
        let mut c = Count::new(Total::default());
        c.answered(&json!({"total_cost_usd": 0.0}));
        assert_eq!(c.used(), (Some(0.0), None));
        // Two answers in one turn.
        let mut c = Count::new(Total::default());
        let own = json!({"usage": {"input_tokens": 10, "output_tokens": 20, "cache_read_input_tokens": 300,
            "cache_creation_input_tokens": 40}});
        c.answered(&own);
        c.answered(&own);
        assert_eq!(c.used(), (None, Some(t(20, 40, 600, 80))));
        // The whole program made 4 calls, the main conversation 2 of them: the helper agent's are the turn's too.
        let mut c = Count::new(Total::default());
        c.starts_at(words("0.0000", NONE));
        c.answered(&result(0.0696, 4, 2));
        assert_eq!(c.used().1, Some(t(400, 2000, 40_000, 4000)));
        // Said in words first, then exactly: the exact one holds, though the words were rounded up.
        let mut c = Count::new(Total::default());
        c.stands_at(words("21.25", NONE));
        c.answered(&json!({"total_cost_usd": 21.2451}));
        assert!(near(c.used().0, 21.2451));
        assert!(near(c.to_keep().and_then(|k| k.cost), 21.2451));
    }
}
