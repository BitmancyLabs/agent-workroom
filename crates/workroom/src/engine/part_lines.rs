//! The lines in a commit's message that name the work in a task's other projects: how they are written and read. What
//! they are for is said in `parts_heads.rs`.
//!
//! Area: Base.

use super::*;

/// How a line that names another project's commit begins: then the part's number, a space, and the commit.
pub(super) const LINE: &str = "Workroom-Part: ";

/// The parts a commit names, each with its commit there.
pub(super) fn named(message: &str) -> Vec<(i64, String)> {
    message
        .lines()
        .filter_map(|line| line.strip_prefix(LINE)?.split_once(' '))
        .filter_map(|(id, commit)| Some((id.parse().ok()?, commit.trim().to_string())))
        .collect()
}

/// The parts that the commit `commit` of a task's own names.
pub(super) fn named_at(wt: &Path, commit: &str) -> Vec<(i64, String)> {
    worktree::message_of(wt, commit)
        .map(|message| named(&message))
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::named;

    #[test]
    fn a_commit_names_the_other_projects_commits_in_lines_of_their_own() {
        let said =
            "T7: Sign in\n\nWorkroom-Part: 8 abc\nWorkroom-Part: x abc\nWorkroom-Part: 12 def\n";
        assert_eq!(named(said), [(8, "abc".to_string()), (12, "def".into())]);
        assert_eq!(named("T7: Workroom-Part: 8 abc"), []);
    }
}
