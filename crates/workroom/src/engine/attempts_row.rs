//! The one row that stands for all attempts at one piece of work, in every list of tasks a person is shown.
//!
//! Which tasks have no row of their own is `attempts::UNDER_A_TRY`, read with [`Engine::tried_now`]. Here the others are taken
//! out of a list, and while the choice is open one row is left for them: that of the attempt that needs the person most
//! (its number, its place in the list), by the title they gave the work, with how all of them stand in words (`try`) and
//! the attempts under it (`attempts`). After the choice the attempts that were not kept show only where discarded tasks
//! show, each with what became of the choice (`attempt`).
//!
//! An attempt stays a task for all that runs, limits, cleans or measures tasks: nothing of that comes here.
//!
//! Area: Turns.

use super::attempts::{could_not_start, lower_first, name_in_trial};
use super::attempts_hidden::{is_hidden, leave_out, say_without_names, words as words_hidden};
use super::notices::Notice;
use super::*;

/// Whether the person archived the task (a row with its `archived_ts` and `archived_working`) after it came to rest, at
/// `rest`. Times are whole seconds: a rest in the second of the archive came after it only when the task worked then.
/// `read_settled_notices` asks the same of a notice, in SQL.
pub(super) fn put_away(task: &Value, rest: impl FnOnce() -> i64) -> bool {
    let away = task["archived_ts"].as_i64().unwrap_or(0);
    away > 0 && rest() <= away - task["archived_working"].as_i64().unwrap_or(0)
}

/// How an attempt stands, as the words of its piece of work count it: in the order in which it needs the person, which is
/// the order they are said in.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Stands {
    Asks,
    WaitsForYou,
    Failed,
    Interrupted,
    CouldNotStart,
    Works,
    Waits,
    Done,
    QuickCheckFound,
    CheckNotPassed,
    Stopped,
    NotStarted,
    Discarded,
}
use Stands::*;

impl Stands {
    /// From the word of `standing.rs` (or `why` of its move) and the attempt's row of [`attempts::tried_rows`].
    fn of(word: &str, attempt: &Value) -> Stands {
        match TaskState::of(&json!({"state": attempt["task_state"]})) {
            Some(TaskState::Discarded) => return Discarded,
            Some(s) if s.closed() => return Done,
            _ => {}
        }
        // Where it stands could not be read: nothing is told as over on a guess.
        Self::named(word, attempt).unwrap_or(Works)
    }

    /// The place of each word there is. A test holds every word of `standing.rs` and `whose_move.rs` to one.
    fn named(word: &str, attempt: &Value) -> Option<Stands> {
        Some(match word {
            "asks" => Asks,
            "before_you_start" | "held" | "decide" | "choice" | "line_stands" | "online_back" => {
                WaitsForYou
            }
            "failed" => Failed,
            "interrupted" => Interrupted,
            "resting" | "restarting" | "starts_later" | "in_line" | "agent_paused"
            | "waits_for_room" | "waits_for_tasks" | "waits_for_items" | "online" => Waits,
            "working" | "line_to_finish" | "finishing" => Works,
            "ready" | "answer" | "answered" | "ended" | "sent_back" | "finished" | "done" => Done,
            // Not that its check did not pass: the check of all the work has not run.
            "quick_check_found" => QuickCheckFound,
            "check_failed" | "check_unsure" => CheckNotPassed,
            "stopped" => Stopped,
            "not_started" if could_not_start(&attempt["task_state"], &attempt["note"]) => {
                CouldNotStart
            }
            "not_started" => NotStarted,
            "discarded" => Discarded,
            _ => return None,
        })
    }

    /// The words for one, and for more than one.
    fn words(self) -> [&'static str; 2] {
        match self {
            Asks => ["asks you", "ask you"],
            WaitsForYou => ["waits for you", "wait for you"],
            Failed => ["failed"; 2],
            Interrupted => ["interrupted"; 2],
            CouldNotStart => ["could not start"; 2],
            Works => ["working"; 2],
            Waits => ["waiting"; 2],
            Done => ["done"; 2],
            QuickCheckFound => ["done (quick check found something)"; 2],
            CheckNotPassed => ["done (check not passed)"; 2],
            Stopped => ["stopped"; 2],
            NotStarted => ["not started"; 2],
            Discarded => ["discarded"; 2],
        }
    }

    /// Something of it still goes on, or will once the person has answered: the choice waits for it.
    fn goes_on(self) -> bool {
        matches!(self, Asks | WaitsForYou | Works | Waits)
    }

    /// It began and has ended: it can be kept.
    fn has_ended(self) -> bool {
        matches!(
            self,
            Failed | Interrupted | Done | QuickCheckFound | CheckNotPassed | Stopped
        )
    }

    /// Which goes first when the person can choose: what is done, before what went wrong.
    fn to_choose(self) -> usize {
        const ORDER: [Stands; 8] = [
            Done,
            QuickCheckFound,
            CheckNotPassed,
            Failed,
            Interrupted,
            Stopped,
            CouldNotStart,
            NotStarted,
        ];
        ORDER.iter().position(|s| *s == self).unwrap_or(ORDER.len())
    }
}

/// A piece of work whose choice is open, as its one row says it.
pub(super) struct Piece {
    try_id: i64,
    title: String,
    /// How it stands, for example "3 attempts: 1 working, 2 done".
    words: String,
    /// It tries a suggestion for an agent (`trials.rs`): there is nothing to choose, and the suggestion's card, not this
    /// row, waits for the person.
    trial: bool,
    /// Something of it still goes on, or will once the person has answered.
    pub(super) runs: bool,
    /// Nothing of it goes on any more: the person can choose.
    choose: bool,
    /// The person archived every attempt, and nothing has happened on them since: it waits for nobody.
    put_away: bool,
    /// The last turn of all attempts, discarded ones too.
    last_turn: i64,
    /// The attempt whose row, number and place it has.
    lead: i64,
    works: bool,
    /// Where the page shows it (`attempts::page_of`).
    page: String,
    /// The attempts, in the order the person named them.
    pub(super) attempts: Vec<Value>,
}

/// What a task's next turn waits for, in the words the page has for it.
pub(super) fn waits_words(task: &Value) -> &str {
    ["line", "waits"]
        .iter()
        .flat_map(|of| [&task[*of]["words"], &task[*of]["why"]])
        .find_map(|w| w.as_str().filter(|w| !w.is_empty()))
        .unwrap_or("")
}

/// The pieces of work of `tried` whose choice is open. `at`: where an attempt stands, with what its next turn waits for.
pub(super) fn pieces(tried: &[Value], at: impl Fn(i64) -> (String, String)) -> Vec<Piece> {
    tried
        .chunk_by(|a, b| a["try_id"] == b["try_id"])
        .filter(|of| of[0]["try_state"] == "open")
        .filter_map(|of| {
            let mut stand: Vec<(Stands, &Value)> = Vec::new();
            let mut attempts = Vec::new();
            for a in of {
                let task = a["task_id"].as_i64().unwrap_or(0);
                let (word, mut waits) = at(task);
                if is_hidden(a) {
                    waits = words_hidden(a, &waits);
                }
                let stands = Stands::of(&word, a);
                attempts.push(json!({
                    "task": task, "n": a["place"], "state": a["task_state"], "stands": word,
                    "says": stands.words()[0], "waits": waits, "name": name_in_trial(a),
                }));
                stand.push((stands, a));
            }
            let trial = name_in_trial(&of[0]).is_some();
            let runs = stand.iter().any(|(s, _)| s.goes_on());
            let choose = stand.iter().any(|(s, _)| s.has_ended()) && !runs;
            let put_away = stand.iter().all(|(s, a)| {
                *s == Discarded || put_away(a, || a["state_ts"].as_i64().unwrap_or(0))
            });
            let turns = of.iter().filter_map(|a| a["last_turn"].as_i64());
            // Of two that stand alike, the first; one that was put away, after all others.
            let lead = stand
                .iter()
                .filter(|(s, _)| *s != Discarded)
                .min_by_key(|(s, a)| {
                    let rank = if choose { s.to_choose() } else { *s as usize };
                    (a["archived_ts"] != json!(0), rank)
                })?;
            let mut kinds: Vec<Stands> = stand.iter().map(|(s, _)| *s).collect();
            kinds.sort();
            let counted: Vec<String> = kinds
                .chunk_by(|a, b| a == b)
                .map(|k| format!("{} {}", k.len(), k[0].words()[usize::from(k.len() > 1)]))
                .collect();
            let may = if choose { "; you can choose now" } else { "" };
            let words = if trial {
                let each = stand
                    .iter()
                    .filter_map(|(s, a)| Some(format!("{}: {}", name_in_trial(a)?, s.words()[0])));
                each.collect::<Vec<_>>().join(" · ")
            } else {
                format!("{} attempts: {}{may}", of.len(), counted.join(", "))
            };
            Some(Piece {
                try_id: of[0]["try_id"].as_i64().unwrap_or(0),
                title: of[0]["title"].as_str().unwrap_or("").to_string(),
                words,
                trial,
                runs,
                choose: choose && !trial,
                put_away,
                last_turn: turns.max().unwrap_or(0),
                lead: lead.1["task_id"].as_i64().unwrap_or(0),
                works: kinds.contains(&Works),
                page: page_of_row(&of[0]),
                attempts,
            })
        })
        .collect()
}

/// The page of the work that a row of [`attempts::tried_rows`] is an attempt at.
fn page_of_row(a: &Value) -> String {
    let int = |key: &str| a[key].as_i64().unwrap_or(0);
    attempts::page_of(int("project_id"), int("try_id"))
}

/// Which attempt a task is, and what became of the choice.
fn attempt_said(a: &Value) -> Value {
    let mut words = format!("Attempt {} of {}", a["place"], a["count"]);
    let name = name_in_trial(a);
    if let Some(name) = name {
        let what = a["trial_kind"].as_str().unwrap_or("note");
        let over = match a["try_state"] == "open" {
            true => "",
            false => ", which is over",
        };
        words = format!("Trial of a {what}{over}: {}.", lower_first(name));
    }
    match a["try_state"].as_str().filter(|_| name.is_none()) {
        Some("kept") => words.push_str(&format!(
            " at this work. Attempt {} was kept, task {}.",
            a["kept_place"], a["kept_task"]
        )),
        Some("none") => words.push_str(" at this work. None was kept."),
        _ => {}
    }
    json!({
        "try": a["try_id"], "n": a["place"], "of": a["count"], "state": a["try_state"], "kept": a["kept_task"],
        "kept_n": a["kept_place"], "words": words, "page": page_of_row(a), "trial": name.is_some(), "name": name,
        "hidden": is_hidden(a),
    })
}

/// When the choice is open to the person, it is what one task waits for, and no attempt by itself. Not when the person has
/// archived all attempts: like any archived task, they wait for nobody. Nor do those of a trial that have ended: what
/// waits is the suggestion.
pub(super) fn say_choice(pieces: &[Piece], task_id: i64, said: &mut Value) {
    let of = |p: &&Piece| p.attempts.iter().any(|a| a["task"] == json!(task_id));
    if pieces.iter().find(of).is_some_and(|p| p.trial && !p.runs) {
        said["who"] = json!("");
        said["level"] = json!("");
        return;
    }
    let open = pieces.iter().find(of).filter(|p| p.is_the_persons());
    let Some(piece) = open else {
        return;
    };
    let mine = piece.lead == task_id;
    said["who"] = json!(if mine { "you" } else { "" });
    said["level"] = json!(if mine { "turn" } else { "" });
    if mine {
        said["why"] = json!("choose");
        said["words"] = json!(piece.words);
        said["not_later"] = json!(later::ATTEMPTS);
    }
}

/// Whose rows are attempts, taken out of `rows` (each with its task's number in `id`), but for one row for each piece of
/// work. `given_up`: the list shows discarded tasks, and so the attempts that were not kept.
pub(super) fn one_row_each(
    rows: Vec<Value>,
    tried: &[Value],
    pieces: &[Piece],
    given_up: bool,
) -> Vec<Value> {
    let costs: HashMap<i64, f64> = rows
        .iter()
        .filter_map(|r| Some((r["id"].as_i64()?, r["cost_usd"].as_f64()?)))
        .collect();
    rows.into_iter()
        .filter_map(|mut row| {
            let Some(a) = tried.iter().find(|a| a["task_id"] == row["id"]) else {
                return Some(row);
            };
            if a["try_state"] != "open" {
                row["attempt"] = attempt_said(a);
                return given_up.then_some(row);
            }
            let piece = pieces.iter().find(|p| json!(p.lead) == row["id"])?;
            row["title"] = json!(piece.title);
            row["try"] = piece.said();
            row["attempts"] = json!(piece.attempts);
            if row["move"].is_object() {
                row["move"]["words"] = json!(piece.words);
            }
            if row["working"].is_boolean() {
                row["working"] = json!(piece.works);
            }
            // What the work has cost is what all of them have.
            let of_it: Vec<f64> = piece
                .attempts
                .iter()
                .filter_map(|a| costs.get(&a["task"].as_i64()?).copied())
                .collect();
            if !of_it.is_empty() {
                row["cost_usd"] = json!(of_it.iter().sum::<f64>());
            }
            if is_hidden(a) {
                leave_out(&mut row, a);
            }
            Some(row)
        })
        .collect()
}

impl Piece {
    pub(super) fn said(&self) -> Value {
        json!({
            "id": self.try_id, "title": self.title, "words": self.words, "choose": self.choose, "works": self.works,
            "page": self.page, "trial": self.trial,
        })
    }

    /// Its number, and how it stands in words.
    pub(super) fn stands(&self) -> (i64, &str) {
        (self.try_id, &self.words)
    }

    /// The choice waits for the person.
    fn is_the_persons(&self) -> bool {
        self.choose && !self.put_away
    }
}

impl Engine {
    /// Where an attempt stands by itself, read now.
    fn attempt_at(&self, task_id: i64, all: &waits::HoldsAll) -> (String, String) {
        self.standing(task_id, all)
            .map(|(task, word, _)| (word.to_string(), waits_words(&task).to_string()))
            .unwrap_or_default()
    }

    /// The pieces of work of `tried`, each attempt read by itself unless its row is in `rows`, with the word for where it
    /// stands in `standing`.
    pub(super) fn pieces_with(&self, tried: &[Value], rows: &[Value]) -> Vec<Piece> {
        let all = waits::HoldsAll::default();
        pieces(tried, |id| {
            match rows.iter().find(|r| r["id"] == json!(id)) {
                Some(r) => (
                    r["standing"].as_str().unwrap_or("").to_string(),
                    waits_words(r).to_string(),
                ),
                None => self.attempt_at(id, &all),
            }
        })
    }

    /// The state's tasks as a person is shown them, with all attempts whole in a list beside them (`attempts`), and what
    /// asks for the person named by the attempt it is about.
    pub(super) fn say_attempts(
        state: &mut Value,
        tasks: Vec<Value>,
        tried: &[Value],
        pieces: &[Piece],
    ) {
        for list in ["waiting", "shares"] {
            let title = if list == "shares" {
                "from_title"
            } else {
                "title"
            };
            for row in state[list].as_array_mut().into_iter().flatten() {
                let task = row["task_id"].as_i64().unwrap_or(0);
                if let Some(name) = attempts::name_in(tried, task) {
                    row[title] = json!(name);
                }
            }
        }
        let own: Vec<Value> = tasks
            .iter()
            .filter_map(|t| {
                let a = tried.iter().find(|a| a["task_id"] == t["id"])?;
                let mut whole = t.clone();
                whole["attempt"] = attempt_said(a);
                // It has who does it, as other parts need it; what is told of how it stands does not say it.
                if is_hidden(a) {
                    say_without_names(&mut whole, a);
                }
                Some(whole)
            })
            .collect();
        if !own.is_empty() {
            state["attempts"] = Value::Array(own);
        }
        state["tasks"] = Value::Array(one_row_each(tasks, tried, pieces, false));
    }

    /// A list the workflows' part made, with one row for all attempts at the same work: a board (`steps`, `strays`), which
    /// shows discarded tasks, or a workflow's `items`.
    pub fn with_one_row_each(&self, mut answer: Value) -> R<Value> {
        let tried = self.tried_now(0)?;
        if tried.is_empty() {
            return Ok(answer);
        }
        let pieces = self.pieces_with(&tried, &[]);
        let fold = |list: &mut Value, given_up: bool| {
            if let Value::Array(rows) = list.take() {
                *list = Value::Array(one_row_each(rows, &tried, &pieces, given_up));
            }
        };
        for step in answer["steps"].as_array_mut().into_iter().flatten() {
            fold(&mut step["tasks"], true);
        }
        for (list, given_up) in [("strays", true), ("items", false)] {
            if answer[list].is_array() {
                fold(&mut answer[list], given_up);
            }
        }
        Ok(answer)
    }

    /// Put on a task's own view, or its status, which attempt it is, and while the choice is open how all of them stand.
    /// `said` is whose move it is.
    pub(super) fn say_attempt(&self, task: &mut Value, move_at: &str) {
        let id = task["id"].as_i64().unwrap_or(0);
        let tried = self.tried_now(id).unwrap_or_default();
        let Some(a) = tried.iter().find(|a| a["task_id"] == json!(id)) else {
            return;
        };
        task["attempt"] = attempt_said(a);
        let pieces = self.pieces_with(&tried, &[]);
        if let Some(piece) = pieces.first() {
            task["try"] = piece.said();
            task["attempts"] = json!(piece.attempts);
            say_choice(&pieces, id, &mut task[move_at]);
        }
    }

    /// The bell for a piece of work of which nothing goes on any more: once, and again only after another turn of an
    /// attempt; an attempt the person discards is no news. Only the clock asks, so that of two attempts that end in the
    /// same moment neither takes the other for one that still runs.
    pub(super) fn tell_of_choices(&self, tried: &[Value]) {
        for piece in self.pieces_with(tried, &[]) {
            if piece.is_the_persons() {
                self.write_notice(Notice {
                    key: format!("{}{}", notices::choice_key(piece.try_id), piece.last_turn),
                    kind: "ready",
                    task_id: piece.lead,
                    room_id: 0,
                    title: format!("{}: you can choose which attempt to keep", piece.title),
                    body: format!("{}.", piece.words),
                });
            }
        }
    }
}

#[cfg(test)]
#[path = "attempts_row_tests.rs"]
mod tests;
