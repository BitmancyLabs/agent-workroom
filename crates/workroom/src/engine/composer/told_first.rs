//! What a message that took a finished task up again has to tell its agent first ([`Extra::preface`]), while it waits: how
//! the task's branch stands now, and where its workflow put it. It is kept with the message, goes with the person's next
//! one that an agent is given, whichever that is, and is told once.

use super::*;
use crate::engine::actions::has_paragraphs;

/// The kept words of a message that was taken back (`workflow_kept`).
const TAKEN_BACK: &str = "told_first";
/// What stands before such words where they are told later than they were written: they say how the files were then.
const SINCE: &str =
    "What follows was so when this task was taken up again; its files may have changed since.";

impl Engine {
    /// The words that wait to be told, each with the waiting message it is kept with (0 for one that was taken back).
    fn told_first(&self, task_id: i64) -> Vec<(i64, String)> {
        let sql = "SELECT id, extra FROM queued WHERE task_id = ?1 AND extra LIKE '%\"preface\":\"%' ORDER BY id";
        let rows = self
            .db(|c| db::rows(c, sql, params![task_id]))
            .unwrap_or_default();
        let kept = self.flow_kept(task_id, TAKEN_BACK);
        let taken_back = (0, kept["preface"].as_str().unwrap_or("").to_string());
        std::iter::once(taken_back)
            .chain(rows.iter().map(|row| {
                let id = row["id"].as_i64().unwrap_or(0);
                (id, Extra::whole_in(row).preface)
            }))
            .filter(|(_, words)| !words.is_empty())
            .collect()
    }

    /// Put them before what `extra` tells already, for a message that goes now. Gives them, for [`Self::first_was_told`].
    /// Not with what Workroom asks for itself, nor with a command of the agent's (`/compact`), which words before it would
    /// make a message: they wait for the next one.
    pub(super) fn with_told_first(
        &self,
        task_id: i64,
        text: &str,
        extra: &mut Extra,
    ) -> Vec<(i64, String)> {
        if extra.ask != crate::engine::writer::Ask::Nothing {
            return Vec::new();
        }
        let mut first = self.told_first(task_id);
        if rest::is_agent_command(text) {
            // Nor is it asked to combine files in those words. What is kept with the command itself outlasts it.
            extra.told_combine = Told::Nothing;
            first.retain(|(id, _)| Some(*id) == extra.queued);
            let fresh = self.kept_with_message(task_id, &std::mem::take(&mut extra.preface));
            for words in first.into_iter().map(|(_, words)| words).chain([fresh]) {
                self.told_first_stays(task_id, &words);
            }
            return Vec::new();
        }
        // Once, also where a command left them for the next message and waits still.
        let mut seen = HashSet::new();
        // They stand there already where the turn waited in line since.
        let mut told: Vec<&str> = first
            .iter()
            .map(|(_, words)| words.as_str())
            .filter(|words| seen.insert(*words) && !has_paragraphs(&extra.preface, words))
            .collect();
        if !told.is_empty() {
            told.insert(0, SINCE);
            let after = std::mem::take(&mut extra.preface);
            told.extend(Some(after.as_str()).filter(|after| !after.is_empty()));
            extra.preface = told.join("\n\n");
        }
        first
    }

    /// The turn `turn` began and its agent was told `first`: no other is. One that waits in line has no number yet.
    pub(super) fn first_was_told(&self, task_id: i64, turn: i64, first: &[(i64, String)]) {
        if turn <= 0 {
            return;
        }
        for (id, _) in first {
            if *id == 0 {
                self.flow_keep(task_id, TAKEN_BACK, &json!({}));
                continue;
            }
            self.save_once(
                &format!("that message {id} has nothing to tell first"),
                |c| {
                    let sql =
                        "UPDATE queued SET extra = json_set(extra, '$.preface', '') WHERE id = ?1";
                    db::exec(c, sql, params![id]).map(|_| ())
                },
            );
        }
    }

    /// What the waiting message `row` has to tell first, as it goes into a turn that runs; empty for nothing.
    pub(in crate::engine) fn told_first_by(&self, row: &Value) -> String {
        match Extra::whole_in(row).preface.as_str() {
            "" => String::new(),
            words => format!("{SINCE}\n\n{words}\n\n"),
        }
    }

    /// The task was finished and is taken up once more: what was to be told of the time before is no longer so.
    pub(in crate::engine) fn told_first_is_over(&self, task_id: i64) {
        self.first_was_told(task_id, 1, &self.told_first(task_id));
    }

    /// A message leaves the task without going to an agent: what it had to tell first waits for the next one.
    pub(super) fn told_first_stays(&self, task_id: i64, words: &str) {
        if !words.is_empty() {
            self.flow_keep(task_id, TAKEN_BACK, &json!({"preface": words}));
        }
    }

    /// What is told before a message, as it is kept with it while it waits: not the words of a choice, which any other turn
    /// may tell first and which join it as it goes ([`Self::choice_with_message`]), nor what another message keeps.
    pub(in crate::engine) fn kept_with_message(&self, task_id: i64, preface: &str) -> String {
        if preface.starts_with(SINCE) {
            return String::new();
        }
        self.without_choice(task_id, preface)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MERGED: &str = "Your earlier work was merged into main.";

    /// A task with two waiting messages, the first of which took it up again.
    fn two_wait(name: &str) -> (testdir::TestDir, Arc<Engine>, i64, i64) {
        let dir = testdir::TestDir::new("wr", name);
        let e = composer::tests::engine_with_a_task(&dir);
        let first = Extra {
            preface: MERGED.into(),
            ..Extra::default()
        };
        let add = |text: &str, with: &Extra| {
            let stored = with.stored_whole().to_string();
            e.db(|c| queue_message(c, 1, text, &stored, false)).unwrap()
        };
        let (a, b) = (
            add("one more thing", &first),
            add("and another", &Extra::default()),
        );
        (dir, e, a, b)
    }

    fn told(e: &Engine, turn: i64) -> String {
        let mut extra = Extra::default();
        let first = e.with_told_first(1, "go on", &mut extra);
        e.first_was_told(1, turn, &first);
        extra.preface
    }

    #[test]
    fn whichever_message_goes_first_tells_what_the_branch_is_and_no_other_does() {
        let (_dir, e, _, _) = two_wait("told-first");
        // A message that only waits in line has told nobody yet; nor does what Workroom asks for itself.
        assert_eq!(told(&e, turn_line::IN_LINE), format!("{SINCE}\n\n{MERGED}"));
        let mut asks = Extra {
            ask: crate::engine::writer::Ask::Combine,
            ..Extra::default()
        };
        assert!(e.with_told_first(1, "go on", &mut asks).is_empty() && asks.preface.is_empty());
        // As its place in the line tells it already.
        let mut there = Extra {
            preface: format!("{MERGED}\n\nThe person chose go."),
            ..Extra::default()
        };
        let was = there.preface.clone();
        assert_eq!(e.with_told_first(1, "go on", &mut there).len(), 1);
        assert_eq!(there.preface, was);
        assert!(told(&e, 7).contains(MERGED));
        assert_eq!(told(&e, 8), "");
    }

    #[test]
    fn a_message_that_is_taken_back_leaves_what_it_had_to_tell_to_the_next() {
        let (_dir, e, a, b) = two_wait("told-first-back");
        e.queued_drop(1, a).unwrap();
        assert!(told(&e, 7).contains(MERGED));
        assert_eq!(told(&e, 8), "");
        // One that is gone already, or is another task's, leaves nothing.
        assert_eq!(e.queued_drop(1, a).unwrap_err().status, 404);
        assert_eq!(e.queued_drop(2, b).unwrap_err().status, 404);
        assert_eq!(
            (told(&e, 9), e.queued(1).unwrap().len()),
            (String::new(), 1)
        );
    }

    /// Words before it would make a command of the agent's a message: it goes bare, and the next message tells them.
    #[test]
    fn a_command_of_the_agent_stays_one_and_leaves_what_is_told_first_to_the_next_message() {
        let (_dir, e, a, _) = two_wait("told-first-command");
        let words = e.queued_drop(1, a).map(|_| told(&e, turn_line::IN_LINE));
        assert!(words.unwrap().contains(MERGED));
        // Written now, with the words of a reopening of its own or none; and sent from among those that wait.
        for fresh in ["", MERGED] {
            let mut extra = Extra {
                preface: fresh.into(),
                ..Extra::default()
            };
            assert!(e.with_told_first(1, "/compact", &mut extra).is_empty());
            assert_eq!(extra.text_after("/compact", true), "/compact");
        }
        assert_eq!(told(&e, 7).matches(MERGED).count(), 1);
        assert_eq!(told(&e, 8), "");
        let (_dir, e, a, _) = two_wait("told-first-command-waits");
        let mut extra = Extra {
            queued: Some(a),
            ..Extra::default()
        };
        assert!(e.with_told_first(1, "/compact", &mut extra).is_empty());
        assert_eq!(told(&e, turn_line::IN_LINE).matches(MERGED).count(), 1);
        e.db(|c| take_queued(c, a)).unwrap();
        assert_eq!(told(&e, 7).matches(MERGED).count(), 1);
        assert_eq!(told(&e, 8), "");
    }

    #[test]
    fn a_task_taken_up_once_more_tells_nothing_of_the_time_before() {
        let (_dir, e, _, _) = two_wait("told-first-over");
        e.told_first_is_over(1);
        assert_eq!(told(&e, 7), "");
        assert_eq!(e.queued(1).unwrap().len(), 2);
    }

    /// The words of a choice stay with the item: an agent's turn that starts before the message tells them, and the
    /// message would tell them again.
    #[test]
    fn a_message_that_waits_is_not_kept_with_the_words_of_a_choice() {
        let (_dir, e, _, _) = two_wait("told-first-choice");
        let choice = json!({"word": "go", "message": "blue", "from": "a", "to": "b", "ts": 1});
        e.flow_keep(1, "choice", &choice);
        let mut extra = Extra {
            preface: MERGED.into(),
            ..Extra::default()
        };
        let words = e.choice_with_message(1, &mut extra).unwrap();
        assert!(extra.preface.contains(&words) && words.contains("blue"));
        assert_eq!(e.kept_with_message(1, &extra.preface), MERGED);
        assert_eq!(e.kept_with_message(1, &words), "");
        // Nor with what another message keeps.
        let mut of_others = Extra::default();
        e.with_told_first(1, "go on", &mut of_others);
        assert_eq!(e.kept_with_message(1, &of_others.preface), "");
    }
}
