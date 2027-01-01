//! What the person said and chose, for the agent of a step as it starts (`start_agent.rs`), and the agent's own last message
//! where it starts anew.
//!
//! Area: Workflow.

use super::told_first::Talk;
use super::*;
use crate::marks::{between_marks, fresh_mark};

impl Engine {
    /// What the person said in a cut turn of the step's run before is told as what they say now, and not as earlier words too:
    /// that turn is dropped, and gives them back, before the earlier ones are read.
    pub(super) fn words_of_the_cut_turn_first(&self, task_id: i64) {
        let sql = "SELECT 1 FROM resume_after_limit WHERE task_id = ?1 AND (extra LIKE '%said\":[%' OR extra LIKE '%heard\":[%')";
        if let Ok(Some(_)) = self.db(|c| db::one(c, sql, params![task_id])) {
            self.drop_cut(task_id, true);
        }
    }

    /// What the old conversation knew, right before what the person says now. What the step shows stands in `parts` from
    /// `before_shown` on.
    pub(super) fn told_earlier(
        &self,
        task_id: i64,
        put: &AgentPut,
        talk: &Talk,
        before_shown: usize,
        parts: &mut Vec<String>,
    ) -> Result<(), String> {
        if talk.long_ago || talk.back_anew {
            let (persons, mut last) = self.said_until_now(task_id).map_err(|r| r.text)?;
            if put.switched {
                last.clear(); // another agent's
            } else if !talk.long_ago {
                // That is of the last turn alone, and a cut one said nothing.
                last = self.own_last(task_id).map_err(|r| r.text)?;
            }
            let last = crate::workflows::message_without_outcome(&last);
            // As `between_marks` puts it: a note that only begins or ends with these words is another.
            let there = format!(" ends it]\n{last}\n[End of ");
            let shown_already = parts[before_shown..].iter().any(|p| p.contains(&there));
            parts.extend(persons_told(&persons));
            if !last.is_empty() && !shown_already {
                let over = last.chars().count().saturating_sub(MAX_OWN_LAST);
                let end: String = last.chars().skip(over).collect();
                let end = between_marks("what you said", &end, &fresh_mark());
                parts.push(format!("{OWN_LAST}\n\n{end}"));
            }
        }
        Ok(())
    }
}

/// What the person says now: the words of the outcome they chose, and their message. Gives what goes with the turn, and
/// what is kept apart should it have to wait.
pub(super) fn told_now(
    chain: &mut Chain,
    chose: Option<&String>,
    parts: &mut Vec<String>,
) -> (composer::Extra, composer::Apart) {
    let own = parts.len();
    if let Some(chose) = chose {
        parts.push(chose.clone());
    }
    let mut extra = composer::Extra::default();
    let mut apart = composer::Apart::default();
    if let Some((comment, with)) = chain.comment.take() {
        // It waited, and the words of the choice came after it.
        let at = with.ahead.as_ref().map_or(parts.len(), |_| own);
        parts.insert(at, format!("The person wrote:\n\n{comment}"));
        extra = with.clone();
        apart.said = Some((comment, with));
    }
    (extra, apart)
}

/// The person's earlier words for an agent that starts anew, each with its time: at most MAX_PERSON_EARLIER characters in
/// all, the oldest left out first, and it says how many.
fn persons_told(said: &[(i64, String)]) -> Option<String> {
    let mut room = MAX_PERSON_EARLIER - PERSON_EARLIER.chars().count() - 60;
    let mut told = String::new();
    for (i, (ts, text)) in said.iter().rev().enumerate() {
        // Cut so that one alone always has room.
        let (at, text) = (crate::cron::utc_text(*ts), clip(text, 5000));
        let one = format!("\n\n{at}:\n\n{text}");
        let Some(left) = room.checked_sub(one.chars().count()) else {
            told = format!("\n\n({} older left out for length){told}", said.len() - i);
            break;
        };
        (room, told) = (left, one + &told);
    }
    (!said.is_empty()).then(|| format!("{PERSON_EARLIER}{told}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_persons_oldest_words_are_left_out_for_length_and_counted() {
        assert_eq!(persons_told(&[]), None);
        for (long, left_out) in [(2500, "(1 older"), (9000, "(2 older")] {
            let told = persons_told(&["a", "b", "c"].map(|s| (0, s.repeat(long)))).unwrap();
            assert!(told.contains(left_out) && !told.contains("aa") && told.contains("cc"));
            assert!(told.chars().count() <= MAX_PERSON_EARLIER);
        }
    }
}
