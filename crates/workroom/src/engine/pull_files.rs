//! Files that a person merges: work that changes one of them is never merged online by GitHub itself, where a project has
//! that done otherwise (`folders.finish_hold`, beside `finish_merge` and empty unless the person fills it).
//!
//! Such work goes online as any other, and somebody merges it there. That is decided as who merges is decided for every
//! Finish (`pull_rules::goes`): the person is told before they send, and what they were told holds to the end. Where it
//! cannot be read which files changed, a person merges too.
//!
//! One file or folder a line, from the top of the project. A name alone (`Makefile`) is any file or folder of that name,
//! wherever it lies; `*` stands for any letters within one name. Big and small letters are taken as the same: a line
//! holds rather too much than too little.
//!
//! Area: Finish.

use super::finish_pull::by_itself;
use super::*;

/// The most lines, and the longest of them.
const LINES: usize = 200;
const LONG: usize = 200;

/// Whether `name` fits a line's part, in which `*` stands for any letters.
fn fits(part: &str, name: &str) -> bool {
    let Some((first, rest)) = part.split_once('*') else {
        return part == name;
    };
    let Some(mut left) = name.strip_prefix(first) else {
        return false;
    };
    let mut parts: Vec<&str> = rest.split('*').collect();
    let last = parts.pop().unwrap_or("");
    for p in parts {
        let Some(at) = left.find(p) else {
            return false;
        };
        left = &left[at + p.len()..];
    }
    left.ends_with(last)
}

/// Whether a line names this file, or a folder that it lies in.
fn holds(line: &str, file: &str) -> bool {
    let (line, file) = (line.to_lowercase(), file.to_lowercase());
    let names: Vec<&str> = file.split('/').collect();
    let whole = line.trim_end_matches('/');
    if !whole.contains('/') {
        // A folder is one only where something lies in it.
        let of = if whole.len() < line.len() {
            &names[..names.len() - 1]
        } else {
            &names[..]
        };
        return of.iter().any(|n| fits(whole, n));
    }
    let parts: Vec<&str> = whole.trim_start_matches('/').split('/').collect();
    let deep =
        names.len() > parts.len() || (names.len() == parts.len() && whole.len() == line.len());
    deep && parts.iter().zip(&names).all(|(p, n)| fits(p, n))
}

/// The lines as they are kept, or why they cannot be.
pub(super) fn lines_of(text: &str) -> Result<String, String> {
    let mut out: Vec<&str> = Vec::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let line = line.strip_prefix("./").unwrap_or(line);
        let parts = line.trim_matches('/').split('/');
        let odd = parts
            .clone()
            .any(|p| p.is_empty() || p == "." || p == ".." || p.contains("**"));
        if odd
            || line.starts_with(['!', '#'])
            || line.contains('\\')
            || line.chars().any(char::is_control)
        {
            return Err(format!(
                "“{}” is not a file or a folder of the project: write it as docs/plan.md or docs/, with * for any letters of a name",
                clip(line, 80)
            ));
        }
        if line.chars().count() > LONG {
            return Err(format!("a line is longer than {LONG} characters"));
        }
        if !out.contains(&line) {
            out.push(line);
        }
    }
    if out.len() > LINES {
        return Err(format!("there are more than {LINES} lines"));
    }
    Ok(out.join("\n"))
}

/// Who merges a task's work online.
pub(super) enum Merges {
    /// GitHub, once the repository's rules are met.
    GitHub,
    /// Somebody there; and which files the task changed that are why, where the project has GitHub merge else.
    Somebody(Vec<String>),
}

/// The first of these files, and how many more there are.
pub(super) fn some(files: &[String]) -> String {
    let first = clip(files.first().map_or("", String::as_str), 120);
    match files.len() {
        0 | 1 => first,
        n => format!("{first} and {} more", n - 1),
    }
}

impl Engine {
    /// Who merges this task's work, as it stands now and by the project's settings now.
    pub(super) fn who_merges(&self, task_id: i64, project: &Value) -> Merges {
        if !by_itself(project) {
            return Merges::Somebody(Vec::new());
        }
        let hold = project["finish_hold"].as_str().unwrap_or("");
        if hold.is_empty() {
            return Merges::GitHub;
        }
        let files = self
            .row("tasks", task_id)
            .map_err(|e| e.text)
            .and_then(|t| {
                let t = self.counted(t);
                let of = |key: &str| t[key].as_str().unwrap_or("").to_string();
                let head = worktree::head(Path::new(&of("worktree")))?;
                worktree::files_between(Path::new(project.folder()), &of("base_sha"), &head)
            });
        let Ok(files) = files else {
            return Merges::Somebody(vec!["files that could not be read".into()]);
        };
        let held: Vec<String> = files
            .into_iter()
            .map(|f| f.path)
            .filter(|f| hold.lines().any(|line| holds(line, f)))
            .collect();
        if held.is_empty() {
            Merges::GitHub
        } else {
            Merges::Somebody(held)
        }
    }

    /// The files (`some`) that have a person merge this task's work, to be kept with it once it is finished; empty for none.
    pub(super) fn held_files(&self, task_id: i64, project: &Value) -> String {
        match self.who_merges(task_id, project) {
            Merges::Somebody(files) if !files.is_empty() => some(&files),
            _ => String::new(),
        }
    }

    /// The files (`some`) that have a person merge this task's finished work, where GitHub merges the project's other
    /// work by itself; none for an attempt still to be chosen from. It asks git: for one task, never for each of a list.
    pub(super) fn person_merges(&self, task: &Value) -> Option<String> {
        let project = self.row("projects", task["project_id"].as_i64()?).ok()?;
        if !by_itself(&project) || self.is_unkept_attempt(task["id"].as_i64()?) {
            return None;
        }
        let ask = self.finish_online_ask(task, &project);
        ask["held"].as_str().map(String::from)
    }

    pub(super) fn github_merges(&self, task_id: i64, project: &Value) -> bool {
        matches!(self.who_merges(task_id, project), Merges::GitHub)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_names_a_file_or_all_that_lies_in_a_folder() {
        for (line, file, is) in [
            ("Makefile", "Makefile", true),
            ("Makefile", "a/b/makefile", true),
            ("Makefile", "Makefile.old", false),
            ("Cargo.*", "crates/x/Cargo.lock", true),
            (".github/", ".github/workflows/ci.yml", true),
            (".github/", ".github", false),
            (".github", ".github/workflows/ci.yml", true),
            ("docs/", "a/docs/plan.md", true),
            ("/docs/", "a/docs/plan.md", false),
            ("docs/plan.md", "docs/plan.md", true),
            ("docs/plan.md", "a/docs/plan.md", false),
            ("docs/plan.md", "docs/plan.md/x", true),
            ("docs/a/", "docs/a", false),
            ("scripts/ci_*", "scripts/ci_one.sh", true),
            ("scripts/ci_*", "scripts/ci_more/x.sh", true),
            ("scripts/ci_*", "scripts/a/ci_one.sh", false),
            ("scripts/*_*.sh", "scripts/a_b.sh", true),
            ("scripts/*_*.sh", "scripts/ab.sh", false),
            ("a*a", "a", false),
            ("SRC/Keys.rs", "src/keys.rs", true),
        ] {
            assert_eq!(holds(line, file), is, "{line} and {file}");
        }
    }

    #[test]
    fn what_is_no_file_of_the_project_is_refused_and_the_rest_is_kept_once() {
        assert_eq!(
            lines_of(" docs/ \r\n\n./Makefile\ndocs/\n").unwrap(),
            "docs/\nMakefile"
        );
        for bad in ["../x", "a//b", "!keep", "# all", "a\\b", "a/**/b", "/", "."] {
            assert!(lines_of(bad).is_err(), "{bad}");
        }
        assert!(lines_of(&"a".repeat(201)).is_err());
    }
}
