//! How often one turn may do a thing: change the project's memory (`memory.rs`), save a project file
//! (`project_files.rs`). Counted in memory only: a turn does not outlive the Workroom that runs it.

use super::lock;
use std::collections::BTreeMap;
use std::sync::Mutex;

/// Past this many turns, those whose id is more than [`KEPT`] below the one at work are forgotten: only running turns
/// count.
const MOST: usize = 500;
const KEPT: i64 = 250;

/// The times each turn did one kind of thing, by the turn's id, and how often it may.
pub(super) struct PerTurn {
    most: usize,
    done: Mutex<BTreeMap<i64, usize>>,
}

impl PerTurn {
    pub(super) const fn at_most(most: usize) -> PerTurn {
        PerTurn {
            most,
            done: Mutex::new(BTreeMap::new()),
        }
    }

    /// Count one more for `turn`; false, and nothing counted, when it did as many as it may.
    pub(super) fn one_more(&self, turn: i64) -> bool {
        let mut done = lock(&self.done);
        let n = done.entry(turn).or_default();
        if *n >= self.most {
            return false;
        }
        *n += 1;
        if done.len() > MOST {
            done.retain(|t, _| *t >= turn - KEPT);
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_turn_does_a_thing_so_often_and_old_turns_are_forgotten() {
        let count = PerTurn::at_most(2);
        assert_eq!(
            [1, 1, 1, 2].map(|t| count.one_more(t)),
            [true, true, false, true]
        );
        for turn in 3..=500 {
            assert!(count.one_more(turn));
        }
        assert!(!count.one_more(1), "500 turns are kept");
        assert!(count.one_more(501));
        assert_eq!(lock(&count.done).keys().next(), Some(&251));
        assert!(count.one_more(1), "and past that the old ones are not");
    }
}
