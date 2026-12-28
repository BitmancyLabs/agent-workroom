//! The check of a task that changes several projects: each project's own, on the work in it, one after the other. It is
//! one check of the task, with one row and one result, and passes when each of them does.
//!
//! A project in which the task has changed nothing is not checked, nor is one that has no check. With neither a part
//! (`task_parts.rs`) nor work in one, it is the project's check as it always was.
//!
//! Area: Checks.

use super::check::CheckEnd;
use super::*;

/// A project's check on the work a task has in it.
pub(super) struct OneCheck {
    /// The project's name; empty for the only one of a task that has no work in another project.
    pub name: String,
    pub project: Value,
    pub worktree: PathBuf,
    pub head: String,
    /// The check copy's name (`Engine::check_commit`).
    pub key: String,
}

impl OneCheck {
    fn command(&self) -> &str {
        self.project["check_command"].as_str().unwrap_or("").trim()
    }
}

/// These as one command, as a person reads it and as a check's row keeps it.
pub(super) fn command_words(all: &[OneCheck]) -> String {
    match all {
        [one] if one.name.is_empty() => one.command().to_string(),
        _ => {
            let each = |c: &OneCheck| format!("{}: {}", c.name, c.command());
            all.iter().map(each).collect::<Vec<_>>().join("; ")
        }
    }
}

/// Whether how long it took can be compared with an earlier run. Not where the task changes several projects: a time limit
/// is one project's and the length is all of theirs. Nor in a project's CI, where it mostly waits for another machine.
pub(super) fn times_compare(all: &[OneCheck]) -> bool {
    all.iter()
        .all(|c| c.name.is_empty() && !check_ci::in_ci(&c.project))
}

/// How each of several ended, for the record: a project by its number alone, as an entry about one names no other. Null
/// where there is one.
pub(super) fn for_the_record(all: &[OneCheck], ends: &[(String, CheckEnd)]) -> Value {
    if all.iter().all(|c| c.name.is_empty()) {
        return Value::Null;
    }
    let each = |(c, (_, end)): (&OneCheck, &(String, CheckEnd))| {
        json!({"project": c.project["id"], "command": c.command(), "state": end.state, "exit_code": end.exit_code,
            "why": clip(&end.why, 600)})
    };
    all.iter().zip(ends).map(each).collect()
}

/// How a check that is over says of the work, the worst first.
fn rank(state: &str) -> usize {
    let order = ["failed", "error", "unsure", "passed"];
    order.iter().position(|s| *s == state).unwrap_or(1)
}

/// The ends of all of them as one. What did not pass is last in the output, whose end is what is kept.
pub(super) fn one_end(mut ends: Vec<(String, CheckEnd)>) -> CheckEnd {
    if ends.len() == 1 && ends[0].0.is_empty() {
        return ends.remove(0).1;
    }
    ends.sort_by_key(|(_, end)| std::cmp::Reverse(rank(end.state)));
    let why: Vec<String> = ends
        .iter()
        .rev()
        .filter(|(_, end)| !end.why.is_empty())
        .map(|(name, end)| format!("{name}: {}", end.why))
        .collect();
    let output: Vec<String> = ends
        .iter()
        .map(|(name, end)| format!("== {name}: {}\n{}", end.state, end.output.trim_end()))
        .collect();
    let (state, exit_code) = ends
        .last()
        .map_or(("error", None), |(_, end)| (end.state, end.exit_code));
    CheckEnd {
        state,
        exit_code,
        output: output.join("\n\n"),
        why: why.join("; "),
    }
}

impl Engine {
    /// The checks that are run on the task's work as it is now.
    pub(super) fn checks_of(&self, task: &Value) -> R<Vec<OneCheck>> {
        let task_id = task["id"].as_i64().unwrap_or(0);
        let one = |row: &Value, head: String, name: bool| -> R<OneCheck> {
            let project = self.row("projects", row["project_id"].as_i64().unwrap_or(0))?;
            let name = if name { &project["name"] } else { &Value::Null };
            Ok(OneCheck {
                name: name.as_str().unwrap_or("").to_string(),
                worktree: PathBuf::from(row["worktree"].as_str().unwrap_or("")),
                key: format!("t{}", row["id"]),
                project,
                head,
            })
        };
        let wt = Path::new(task["worktree"].as_str().unwrap_or(""));
        let head = worktree::head(wt).unwrap_or_default();
        let changed = |row: &Value, head: &str| {
            let text = |key: &str| row[key].as_str().unwrap_or("");
            !worktree::same_files(Path::new(text("worktree")), text("base_sha"), head)
        };
        let mut parts = self.parts_with_work(task_id)?;
        parts.retain(|(part, at)| changed(part, at));
        let mut all = Vec::new();
        if parts.is_empty() || changed(task, &head) {
            all.push(one(task, head, !parts.is_empty())?);
        }
        for (part, at) in parts {
            all.push(one(&part, at, true)?);
        }
        all.retain(|c| !c.command().is_empty());
        Ok(all)
    }

    /// Whether two versions wait to be made one in a copy of the task's (`combining.rs`). Asked at every turn: it starts no
    /// git program.
    pub(super) fn combining(&self, task_id: i64) -> bool {
        let there = |t: &Value| worktree::merging(Path::new(t["worktree"].as_str().unwrap_or("")));
        self.row("tasks", task_id).is_ok_and(|t| there(&t))
            || self
                .parts_of(task_id)
                .is_ok_and(|parts| parts.iter().any(there))
    }

    /// The files with two versions in the copies that a check of the task is about, the `quick` one or the full one: which
    /// they are and of which merge, to know them again by, and in words what the check does. Nothing open costs no git
    /// program.
    pub(super) fn two_open(&self, task: &Value, quick: bool) -> Option<(String, String)> {
        let own = PathBuf::from(task["worktree"].as_str().unwrap_or(""));
        let mut copies = vec![(own, String::new())];
        if !quick && self.combining(task["id"].as_i64().unwrap_or(0)) {
            let all = self.checks_of(task).unwrap_or_default();
            copies = all.into_iter().map(|c| (c.worktree, c.name)).collect();
        }
        copies.retain(|(wt, _)| worktree::merging(wt));
        let (mut which, mut files) = (String::new(), Vec::new());
        for (wt, p) in copies {
            let open = worktree::unmerged(&wt).unwrap_or_default();
            let (at, comes) = (worktree::head(&wt), worktree::merge_head(&wt));
            which += &format!("{at:?} {comes:?} {open:?} ");
            let of = if p.is_empty() { p } else { format!(" in {p}") };
            files.extend(open.into_iter().map(|f| f + &of));
        }
        let rest = files.len().saturating_sub(3);
        let more = (rest > 0).then(|| format!(" and {rest} more"));
        let named = files[..files.len() - rest].join(", ") + &more.unwrap_or_default();
        let why = format!("waits until there is one version of {named}: two are open now");
        (!files.is_empty()).then_some((which, why))
    }

    /// Whether the check of the task's work runs `when` (`check::CHECK_WHEN`), by what its project says. Of a task that
    /// changes several, whether one of those it changed says so: what is to be checked before it goes in anywhere is
    /// checked, and a check that somebody wants to be asked for does not start by itself.
    pub(super) fn check_is(&self, task: &Value, project: &Value, when: &str) -> bool {
        let task_id = task["id"].as_i64().unwrap_or(0);
        if self.parts_of(task_id).is_ok_and(|parts| parts.is_empty()) {
            return check::check_when(project) == when;
        }
        match self.checks_of(task) {
            Ok(all) => all.iter().any(|c| check::check_when(&c.project) == when),
            Err(_) => check::check_when(project) == when,
        }
    }

    /// Whether `command` is what a check of the task's work runs now, by the settings of each project it changes.
    pub(super) fn is_check_now(&self, task_id: i64, project: &Value, command: &str) -> bool {
        let of_all = || {
            let task = self.row("tasks", task_id)?;
            Ok::<_, Refusal>(command_words(&self.checks_of(&task)?))
        };
        project["check_command"] == command || of_all().is_ok_and(|now| now == command)
    }

    /// Whether the task's project or one that it changes too has a check.
    pub(super) fn any_check(&self, task_id: i64) -> R<bool> {
        let mut projects = vec![self.task(task_id)?.project_id];
        for part in self.parts_of(task_id)? {
            projects.push(part["project_id"].as_i64().unwrap_or(0));
        }
        for id in projects {
            if !self.project(id)?.check_command.trim().is_empty() {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// The command that checks the task's work as it is now, in words; empty where nothing does.
    pub(super) fn check_words_of(&self, task: &Value) -> String {
        self.checks_of(task)
            .map(|all| command_words(&all))
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn end(state: &'static str, code: i32, output: &str) -> CheckEnd {
        CheckEnd {
            state,
            exit_code: Some(code),
            output: output.into(),
            why: match state {
                "passed" => String::new(),
                _ => format!("it ended with {code}"),
            },
        }
    }

    #[test]
    fn it_passes_when_each_does_and_says_last_what_did_not() {
        let both = one_end(vec![
            ("app".into(), end("passed", 0, "fine\n")),
            ("login".into(), end("passed", 0, "good\n")),
        ]);
        assert_eq!((both.state, both.exit_code), ("passed", Some(0)));
        assert_eq!(both.why, "");
        let one = one_end(vec![
            ("app".into(), end("failed", 2, "broken\n")),
            ("login".into(), end("passed", 0, "good\n")),
            ("docs".into(), end("unsure", 0, "?\n")),
        ]);
        assert_eq!((one.state, one.exit_code), ("failed", Some(2)));
        assert_eq!(one.why, "app: it ended with 2; docs: it ended with 0");
        assert_eq!(
            one.output,
            "== login: passed\ngood\n\n== docs: unsure\n?\n\n== app: failed\nbroken"
        );
    }

    #[test]
    fn times_are_compared_only_of_one_projects_check_on_this_machine() {
        let one = |name: &str, ci: &str| OneCheck {
            name: name.into(),
            project: json!({"check_command": "make", "check_ci": ci}),
            worktree: PathBuf::new(),
            head: String::new(),
            key: String::new(),
        };
        assert!(times_compare(&[one("", "")]));
        assert!(!times_compare(&[one("", "github")]));
        assert!(!times_compare(&[one("app", ""), one("login", "")]));
    }

    #[test]
    fn the_only_check_of_a_task_with_one_project_is_as_it_ended() {
        let alone = one_end(vec![(String::new(), end("failed", 1, "broken\n"))]);
        assert_eq!(alone.output, "broken\n");
        assert_eq!(alone.why, "it ended with 1");
    }
}
