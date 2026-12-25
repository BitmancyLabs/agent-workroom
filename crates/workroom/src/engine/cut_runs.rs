//! The agent's runs that a stop of Workroom ended.
//!
//! A run the agent asked for (`run_check`, also the project's quick check asked for so) lives in this process: the
//! line the runs stand in (`check_line.rs`) is empty after a start. The conversation still had each one's last note,
//! "waits" or "goes", and nothing ever followed it. So the page showed such a check as going for ever, and the agent,
//! which went on with its turn and asked for the result, was told only that there is no such run.
//!
//! A start closes each of them with a note of its own (`"check_try": "cut"`, a quick check's `"check_quick": "cut"`):
//! the page says that the check did not end and why, `wait_for` answers with that ([`Engine::run_cut`]), and the turn
//! that goes on is told at its start which of its runs ended so (`recover.rs`), so that it does not ask first.
//!
//! How far the conversations were looked through is kept in the table `upkeep` (`cut_runs`, the last event's number),
//! so each start reads only what the last life of Workroom wrote. The first time there is no such mark: then it looks
//! at the last [`FIRST`] events, in which runs of earlier lives stand open too. Those are closed as from "earlier":
//! with no time, since nobody knows when they ended, and no turn that goes on now is told of them.
//!
//! Area: Checks.

use super::*;

/// How many events back the first look goes, with no mark of an earlier one.
const FIRST: i64 = 50_000;

/// The words a run's note has while the run has not ended.
const OPEN: [&str; 3] = ["waiting", "room", "running"];

/// The word of the note that closes a run a stop ended.
pub(super) const CUT: &str = "cut";

/// A run that a stop of Workroom ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct CutRun {
    pub n: i64,
    pub command: String,
    pub quick: bool,
    /// It had begun: its command ran at some time. One that had not was never made.
    pub began: bool,
    /// About how many seconds it had gone when Workroom was last seen at work; none for one that did not go then
    /// (it waited), and for one of an earlier life.
    pub went: Option<i64>,
    /// It was found at the first look: it may have ended at any earlier stop.
    pub earlier: bool,
}

/// How long at the least, in words: "at least 4 minutes"; nothing under a minute. When Workroom stopped is known only
/// as the time of the last thing it wrote down, so a run went for this long or longer, never shorter.
fn at_least(secs: i64) -> Option<String> {
    match secs / 60 {
        m if m < 1 => None,
        1 => Some("at least a minute".to_string()),
        m => Some(format!("at least {m} minutes")),
    }
}

/// The longest command named whole to an agent; a longer one is named by its beginning.
const NAMED: usize = 200;

impl CutRun {
    /// As the agent knows it: by its command, or as the quick check.
    fn named(&self) -> String {
        if self.quick {
            format!("run {} (the quick check)", self.n)
        } else {
            let mut command: String = self.command.chars().take(NAMED).collect();
            if command.len() < self.command.len() {
                command.push_str("...");
            }
            format!("run {} (`{command}`)", self.n)
        }
    }

    /// The line of the conversation that closes it.
    fn note(&self) -> Value {
        let what = if self.quick {
            "The project's quick check".to_string()
        } else {
            format!("The check `{}`", self.command)
        };
        let text = match (self.began, self.went.and_then(at_least)) {
            (_, Some(time)) => format!(
                "{what} had not ended when Workroom was started again: it was ended there, after {time}."
            ),
            (true, None) => format!(
                "{what} had begun and had not ended when Workroom was started again: it was ended there."
            ),
            (false, None) => {
                format!("{what} had not begun when Workroom was started again, and was not run.")
            }
        };
        let mark = if self.quick {
            "check_quick"
        } else {
            "check_try"
        };
        let mut note = json!({"text": text, mark: CUT, "run": self.n, "command": self.command, "began": self.began});
        if let Some(secs) = self.went {
            note["went_s"] = json!(secs);
        }
        if self.earlier {
            note["earlier"] = json!(true);
        }
        note
    }

    /// What the agent is told of it: as an answer to `wait_for`, and in a list at the start of the turn that goes on.
    pub(super) fn said(&self) -> String {
        let named = self.named();
        match (self.began, self.went.and_then(at_least)) {
            (_, Some(time)) => format!("{named} had gone for {time} and was ended with it"),
            (true, None) => format!("{named} had begun and was ended with it"),
            (false, None) => format!("{named} had not begun and was not made"),
        }
    }
}

/// What a turn that goes on after a restart is told of the runs that ended with it; nothing where there are none.
pub(super) fn told(runs: &[CutRun]) -> String {
    if runs.is_empty() {
        return String::new();
    }
    let said: Vec<String> = runs.iter().map(CutRun::said).collect();
    format!(
        " Of the checks you had asked for, {}: nothing of that has a result, and nothing you did caused it. Ask again with run_check for what you still need.",
        said.join("; ")
    )
}

/// The runs among `notes` (each a row with `ts`, `task_id` and `data`, in their order) whose last note says that they
/// wait or go, by task. `stopped`: when Workroom was last seen at work; none at the first look, where a run may be of
/// any earlier life.
fn unended(notes: &[Value], stopped: Option<i64>) -> Vec<(i64, CutRun)> {
    // By task and run: the last word, and what is known of the run.
    let mut last: BTreeMap<(i64, i64), (String, CutRun)> = BTreeMap::new();
    for row in notes {
        let Some(data) = row["data"]
            .as_str()
            .and_then(|d| serde_json::from_str::<Value>(d).ok())
        else {
            continue;
        };
        // Workroom's own, after a turn: no agent waits for it, and `quick_checks_after_restart` says how it ended.
        if data["after_turn"] == true {
            continue;
        }
        let (word, quick) = match (data["check_try"].as_str(), data["check_quick"].as_str()) {
            (Some(w), _) => (w, false),
            (None, Some(w)) => (w, true),
            _ => continue,
        };
        // A note from before runs had numbers cannot be told from another's.
        let (Some(task), Some(n)) = (row["task_id"].as_i64(), data["run"].as_i64()) else {
            continue;
        };
        let (said, run) = last.entry((task, n)).or_insert_with(|| {
            let run = CutRun {
                n,
                command: String::new(),
                quick,
                began: false,
                went: None,
                earlier: stopped.is_none(),
            };
            (String::new(), run)
        });
        *said = word.to_string();
        if let Some(command) = data["command"].as_str() {
            run.command = command.to_string();
        }
        let goes = word == "running";
        run.began |= goes;
        // One that went and waits again (for memory, say) does not go.
        run.went = stopped
            .filter(|_| goes)
            .map(|at| (at - row["ts"].as_i64().unwrap_or(at)).max(0));
    }
    last.into_iter()
        .filter(|(_, (word, _))| OPEN.contains(&word.as_str()))
        .map(|((task, _), (_, run))| (task, run))
        .collect()
}

impl Engine {
    /// At a start, before anything runs: every run that the conversations still show as waiting or going is closed
    /// with a note of its own. Nothing of the last life of Workroom goes any more, so each of them is one a stop ended.
    pub(super) fn close_open_runs(&self) {
        let number = |sql: &str| {
            self.db(|c| db::one(c, sql, []))
                .ok()
                .flatten()
                .and_then(|r| r["n"].as_i64())
        };
        // With no event yet there is nothing to close, and the mark is written all the same: the next start is then
        // no first look.
        let upto = number("SELECT MAX(id) AS n FROM events").unwrap_or(0);
        let mark = number("SELECT lines AS n FROM upkeep WHERE name = 'cut_runs'");
        let from = mark.unwrap_or_else(|| (upto - FIRST).max(0));
        if from < upto {
            // By the events' own numbers, a short range of them: the index by kind would read every note there is.
            let notes = self
                .db(|c| {
                    db::rows(
                        c,
                        "SELECT ts, task_id, data FROM events NOT INDEXED WHERE id > ?1 AND id <= ?2 AND kind = 'note' \
                         AND (data LIKE '%\"check_try\":%' OR data LIKE '%\"check_quick\":%') ORDER BY id",
                        params![from, upto],
                    )
                })
                .unwrap_or_default();
            let stopped = self
                .db(|c| db::one(c, "SELECT ts FROM events WHERE id = ?1", params![upto]))
                .ok()
                .flatten()
                .and_then(|r| r["ts"].as_i64());
            // With no mark the runs may be of any earlier life: when they ended is not known.
            for (task, run) in unended(&notes, stopped.filter(|_| mark.is_some())) {
                self.emit(task, 0, "note", run.note());
            }
        }
        // After the notes: a stop in between is looked through again, and finds them closed.
        let _ = self.db(|c| {
            db::exec(
                c,
                "INSERT INTO upkeep (name, stage, lines, ts) VALUES ('cut_runs', 'looked', \
                 (SELECT COALESCE(MAX(id), 0) FROM events), ?1) \
                 ON CONFLICT(name) DO UPDATE SET lines = excluded.lines, ts = excluded.ts",
                params![now()],
            )
        });
    }

    /// The runs of the task that the last stop ended, where its agent was told nothing since: what the turn that goes
    /// on is to be told ([`told`]). Not those found at the first look, which may be of any earlier life.
    pub(super) fn runs_cut(&self, task_id: i64) -> Vec<CutRun> {
        let notes = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT data FROM events WHERE task_id = ?1 AND kind = 'note' \
                     AND id > COALESCE((SELECT MAX(id) FROM events WHERE task_id = ?1 AND kind = 'prompt'), 0) \
                     AND (data LIKE '%\"check_try\":\"cut\"%' OR data LIKE '%\"check_quick\":\"cut\"%') ORDER BY id",
                    params![task_id],
                )
            })
            .unwrap_or_default();
        notes
            .iter()
            .filter_map(|row| serde_json::from_str::<Value>(row["data"].as_str()?).ok())
            .filter_map(|d| cut_run(&d))
            .filter(|run| !run.earlier)
            .collect()
    }

    /// Run `n` of the task, when a stop ended it: what `wait_for` answers.
    pub(super) fn run_cut(&self, task_id: i64, n: i64) -> Option<String> {
        let row = self
            .db(|c| {
                db::one(
                    c,
                    "SELECT data FROM events WHERE task_id = ?1 AND kind = 'note' AND json_valid(data) \
                     AND CAST(json_extract(data, '$.run') AS INTEGER) = ?2 \
                     AND COALESCE(json_extract(data, '$.check_try'), json_extract(data, '$.check_quick')) IS NOT NULL \
                     ORDER BY id DESC LIMIT 1",
                    params![task_id, n],
                )
            })
            .ok()??;
        let run = cut_run(&serde_json::from_str::<Value>(row["data"].as_str()?).ok()?)?;
        let said = run.said();
        Some(format!(
            "Workroom was started again before this run ended: {said}. It has no result, and nothing you did caused it. Ask for it again with run_check if you still need it."
        ))
    }
}

/// The run a closing note is of; none for any other note.
fn cut_run(data: &Value) -> Option<CutRun> {
    let quick = match (data["check_try"].as_str(), data["check_quick"].as_str()) {
        (Some(CUT), _) => false,
        (None, Some(CUT)) => true,
        _ => return None,
    };
    Some(CutRun {
        n: data["run"].as_i64()?,
        command: data["command"].as_str().unwrap_or("").to_string(),
        quick,
        began: data["began"] == true,
        went: data["went_s"].as_i64(),
        earlier: data["earlier"] == true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(ts: i64, task: i64, data: Value) -> Value {
        json!({"ts": ts, "task_id": task, "data": data.to_string()})
    }

    fn run(n: i64, command: &str, quick: bool, began: bool, went: Option<i64>) -> CutRun {
        CutRun {
            n,
            command: command.into(),
            quick,
            began,
            went,
            earlier: false,
        }
    }

    fn notes() -> Vec<Value> {
        vec![
            // Ended by itself.
            note(
                100,
                7,
                json!({"check_try": "running", "run": 1, "command": "make a"}),
            ),
            note(
                130,
                7,
                json!({"check_try": "passed", "run": 1, "command": "make a"}),
            ),
            // Went for 4 minutes when Workroom was last seen.
            note(
                140,
                7,
                json!({"check_try": "room", "run": 2, "command": "make b"}),
            ),
            note(
                160,
                7,
                json!({"check_try": "running", "run": 2, "command": "make b"}),
            ),
            // Had not begun.
            note(
                170,
                7,
                json!({"check_try": "waiting", "run": 3, "command": "make c"}),
            ),
            // Another task's quick check with the same number.
            note(
                395,
                9,
                json!({"check_quick": "running", "run": 2, "command": "lint"}),
            ),
            // Dropped when its turn ended, closed by an earlier start, and one with no number.
            note(
                396,
                9,
                json!({"check_try": "dropped", "run": 3, "command": "x"}),
            ),
            note(
                397,
                9,
                json!({"check_try": "waiting", "run": 4, "command": "y"}),
            ),
            note(398, 9, json!({"check_try": CUT, "run": 4, "command": "y"})),
            note(399, 9, json!({"check_try": "running", "command": "old"})),
            note(400, 9, json!({"text": "any other note"})),
            // Workroom's own quick check after a turn is closed by what runs it again.
            note(
                400,
                9,
                json!({"check_quick": "running", "run": 5, "command": "lint", "after_turn": true}),
            ),
            // Went, then waited again for room on the machine: it had begun, and does not go.
            note(
                300,
                11,
                json!({"check_quick": "running", "run": 1, "command": "big"}),
            ),
            note(
                350,
                11,
                json!({"check_quick": "room", "run": 1, "command": "big"}),
            ),
        ]
    }

    #[test]
    fn only_a_run_whose_last_note_says_it_waits_or_goes_was_cut() {
        assert_eq!(
            unended(&notes(), Some(400)),
            vec![
                (7, run(2, "make b", false, true, Some(240))),
                (7, run(3, "make c", false, false, None)),
                (9, run(2, "lint", true, true, Some(5))),
                (11, run(1, "big", true, true, None)),
            ]
        );
    }

    #[test]
    fn at_the_first_look_a_run_may_be_of_any_earlier_life_and_gets_no_time() {
        let earlier = |r: CutRun| CutRun {
            went: None,
            earlier: true,
            ..r
        };
        assert_eq!(
            unended(&notes(), None),
            vec![
                (7, earlier(run(2, "make b", false, true, None))),
                (7, earlier(run(3, "make c", false, false, None))),
                (9, earlier(run(2, "lint", true, true, None))),
                (11, earlier(run(1, "big", true, true, None))),
            ]
        );
    }

    #[test]
    fn the_closing_note_says_what_the_page_and_the_agent_need() {
        let went = run(2, "make b", false, true, Some(240));
        let waited = run(3, "make c", false, false, None);
        let quick = run(4, "lint", true, true, Some(20));
        let again = run(5, "big", false, true, None);
        let note = went.note();
        assert_eq!(
            (
                &note["check_try"],
                &note["run"],
                &note["began"],
                &note["went_s"]
            ),
            (&json!("cut"), &json!(2), &json!(true), &json!(240))
        );
        assert!(note["text"]
            .as_str()
            .unwrap()
            .ends_with("ended there, after at least 4 minutes."));
        // No time that the page would show as measured, and none at all for one that did not go.
        assert!(note.get("duration_ms").is_none() && waited.note().get("went_s").is_none());
        assert_eq!(waited.note()["began"], false);
        assert_eq!(quick.note()["check_quick"], "cut");
        assert!(quick.note()["text"]
            .as_str()
            .unwrap()
            .starts_with("The project's quick check had begun and had not ended"));
        assert!(again.note()["text"]
            .as_str()
            .unwrap()
            .contains("had begun and had not ended"));
        // Read back from its note, a run is the same run, one of an earlier life too.
        let old = CutRun {
            earlier: true,
            ..again.clone()
        };
        for run in [&went, &waited, &quick, &again, &old] {
            assert_eq!(cut_run(&run.note()).as_ref(), Some(run));
        }
        assert_eq!(cut_run(&json!({"check_try": "passed", "run": 1})), None);
        // The agent is told of every run it asked for, the quick check by its name.
        let told = told(&[went, waited, quick, again]);
        assert!(
            told.contains("run 2 (`make b`) had gone for at least 4 minutes and was ended with it; run 3 (`make c`) had not begun and was not made; run 4 (the quick check) had begun and was ended with it; run 5 (`big`) had begun and was ended with it")
                && told.contains("Ask again with run_check"),
            "{told}"
        );
        assert_eq!(super::told(&[]), "");
        // The time is the least it can have been, and under a minute none is said.
        assert_eq!(
            [0, 59, 60, 119, 120].map(at_least),
            [
                None,
                None,
                Some("at least a minute".to_string()),
                Some("at least a minute".to_string()),
                Some("at least 2 minutes".to_string())
            ]
        );
        // A long command is named by its beginning.
        let long = run(6, &"x".repeat(900), false, false, None);
        assert_eq!(long.named(), format!("run 6 (`{}...`)", "x".repeat(200)));
    }
}
