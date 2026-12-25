//! The file that keeps two tasks from fitting together: on the project's page, one line when the same file had to be
//! combined in several of the last finished tasks, with a way out of it.
//!
//! - It is **counted from the record**, and nothing is kept for it: an update that met newer work names the files it
//!   met it in (`task.update`, `conflicts`), and a choice between two versions names its file (`task.version`). A task
//!   counts once for a file, however often it was combined.
//! - **3 of the last 10 finished tasks** ([`MANY`], [`LAST`]). Replayed on the 220 merges of Workroom's own repository
//!   up to Dec 23, 2026: at 3 the line named two lists every task added a line to, and one source file that was taken
//!   apart later; at 2 it stood there half as often again;
//!   at 4 it came later for the same two lists.
//! - **One file**, the worst. It goes away by itself: with the clashes, with the file, or once the person does not want
//!   to hear of it (`clash_quiet`, for that file in that project).
//! - Files the project lists as written by a command (`made.rs`) don't count: Workroom writes those again itself.
//! - It only says so. No agent starts, no message goes out, and it is not among what waits for the person. The task it
//!   offers is put into the New task form, for the person to read, change and create.
//! - It never leads to both sides of a clash being kept without anyone looking: of 29 places where both sides had only
//!   added lines, that would have been wrong in 17.

use super::made::MadeFiles;
use super::*;

/// How many of a project's last finished tasks are looked at, and in how many of them a file has to be combined.
const LAST: usize = 10;
const MANY: usize = 3;
/// The longest file name that is taken.
const MAX_NAME: usize = 4096;

/// Files that a person writes in a program of its own, and that can't be split by an agent without asking them.
const DOCUMENTS: [&str; 34] = [
    "ai", "csv", "doc", "docm", "docx", "dotx", "gif", "indd", "jpeg", "jpg", "key", "numbers",
    "odg", "odp", "ods", "odt", "pages", "pdf", "png", "potx", "ppt", "pptm", "pptx", "psd", "rtf",
    "svg", "tif", "tiff", "tsv", "webp", "xls", "xlsb", "xlsm", "xlsx",
];

/// A file, and in how many of the last finished tasks it had to be combined.
#[derive(Debug, PartialEq, Eq)]
struct Clashing {
    file: String,
    tasks: usize,
}

/// The files an entry says newer work was met in.
fn conflicts(detail: &Value) -> Vec<&str> {
    let files = detail["conflicts"].as_array().into_iter().flatten();
    files.filter_map(Value::as_str).collect()
}

/// Whether [`clashing`] reads an entry: one of a finished task that says it was finished, opened again, or met newer
/// work. It passes over every other, so those need not be kept for it.
fn counts(e: &Value, finished: &HashSet<String>) -> bool {
    let of = ["task.merge", "task.update", "task.reopen", "task.version"];
    e["action"].as_str().is_some_and(|a| of.contains(&a))
        && e["subject"].as_str().is_some_and(|s| finished.contains(s))
}

/// The files that had to be combined in the last [`LAST`] of these finished tasks, the most often first, then the one
/// that was combined last; and how many tasks that are. `entries`: the record's entries, oldest first, each with its
/// place in the record; one that [`counts`] is false for may be left out.
fn clashing<'a>(
    entries: impl Iterator<Item = (usize, &'a Value)>,
    finished: &HashSet<String>,
) -> (Vec<Clashing>, usize) {
    // By task: when it was finished last, and the files, each with when it was combined last.
    let mut tasks: HashMap<&str, (usize, HashMap<&str, usize>)> = HashMap::new();
    for (at, e) in entries {
        let Some(task) = e["subject"].as_str().filter(|s| finished.contains(*s)) else {
            continue;
        };
        let (action, detail) = (e["action"].as_str().unwrap_or(""), &e["detail"]);
        let files: Vec<&str> = match action {
            "task.merge" => {
                tasks.entry(task).or_default().0 = at;
                continue;
            }
            "task.update" => conflicts(detail),
            // Finished once and opened again: what it does from here on is new work, and what it met before is past.
            "task.reopen" if detail["was"] == "merged" => {
                tasks.entry(task).or_default().1.clear();
                conflicts(detail)
            }
            "task.version" => detail["file"].as_str().into_iter().collect(),
            _ => continue,
        };
        let known = &mut tasks.entry(task).or_default().1;
        known.extend(files.into_iter().map(|f| (f, at)));
    }
    let mut last: Vec<_> = tasks.into_values().collect();
    last.sort_by_key(|(merged, _)| std::cmp::Reverse(*merged));
    last.truncate(LAST);
    let mut files: HashMap<&str, (usize, usize)> = HashMap::new();
    for (file, at) in last.iter().flat_map(|(_, files)| files) {
        let seen = files.entry(file).or_default();
        *seen = (seen.0 + 1, seen.1.max(*at));
    }
    let mut files: Vec<_> = files.into_iter().collect();
    files.sort_by_key(|(file, seen)| (std::cmp::Reverse(*seen), *file));
    let files = files
        .into_iter()
        .map(|(file, (tasks, _))| Clashing {
            file: file.to_string(),
            tasks,
        })
        .collect();
    (files, last.len())
}

/// Is it a file for people, such as a spreadsheet, rather than one of a program's?
fn is_document(file: &str) -> bool {
    file.rsplit_once('.')
        .is_some_and(|(_, end)| DOCUMENTS.contains(&end.to_lowercase().as_str()))
}

/// The task that is offered: its title and what it asks for. `ask_first`: the file is somebody's document, so the agent
/// proposes and changes nothing.
fn way_out(c: &Clashing, of: usize, ask_first: bool) -> (String, String) {
    // An agent may have chosen the name: it stays on its line, with nothing in it that can't be seen.
    let unseen = |c: char| {
        c.is_control()
            || matches!(c, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
    };
    let file = c.file.replace(unseen, " ");
    let name = file.rsplit('/').next().unwrap_or(&file);
    let seen = format!(
        "The file “{file}” was changed in two places at once in {} of this project's last {of} finished tasks. Each time, \
         the finished work had to wait until the two versions were combined or one of them was chosen.",
        c.tasks
    );
    let ask = if ask_first {
        "Look at what the file holds and which parts of it the tasks change. Then propose how two tasks can stay out of \
         each other's way: who writes which part, or one file for each part. Only propose it. Don't change the file, \
         take it apart or move anything out of it before I say yes. If it is better left as it is, say why."
    } else {
        "Look at how the file is used and why tasks meet in it. Then change it so that two tasks don't: often that is \
         one small file for each entry, put together where they are needed. Keep all that reads it working. If a command \
         writes the file, don't split it: tell me the command, which I can set in the project's settings under “Files a \
         command writes”. If the file is better left as it is, change nothing and say why."
    };
    (
        format!("Keep tasks from clashing in {}", clip(name, 60)),
        format!("{seen}\n\n{ask}"),
    )
}

impl Engine {
    /// `GET /api/projects/N/clashes`: the file that had to be combined most often in the project's last finished tasks,
    /// with the task that is offered for it; `clash` is null while no file is.
    pub fn clashes_view(&self, project_id: i64) -> R<Value> {
        let project = self.row("projects", project_id)?;
        Ok(json!({"clash": self.worst_clash(&project)?}))
    }

    fn worst_clash(&self, project: &Value) -> R<Option<Value>> {
        let id = project["id"].as_i64().unwrap_or(0);
        let finished: HashSet<String> = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT id FROM seen_tasks WHERE project_id = ?1 AND state = 'merged'",
                    params![id],
                )
            })?
            .iter()
            .filter_map(|t| t["id"].as_i64().map(subject))
            .collect();
        // The whole record is passed over for it, so not where there can be nothing.
        if finished.len() < MANY {
            return Ok(None);
        }
        let quiet: HashSet<String> = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT path AS file FROM clash_quiet WHERE project_id = ?1",
                    params![id],
                )
            })?
            .iter()
            .filter_map(|r| r["file"].as_str().map(String::from))
            .collect();
        let made = MadeFiles::of(project).map_or(Vec::new(), |m| m.files);
        let (repo, base) = (Path::new(project.folder()), project.base_branch());
        // Only what the count reads is kept, each with its place in the record: the order is what it goes by.
        let mut at = 0;
        let mut met = Vec::new();
        self.record_each(&mut |e| {
            if counts(e, &finished) {
                met.push((at, e.clone()));
            }
            at += 1;
        })?;
        let (files, of) = clashing(met.iter().map(|(at, e)| (*at, e)), &finished);
        let worst = files
            .into_iter()
            .take_while(|c| c.tasks >= MANY)
            .filter(|c| !quiet.contains(&c.file) && !worktree::is_made(&made, &c.file))
            // Taken apart or removed since: there is nothing to meet in any more. Of a plain folder the person may have
            // done so since it was last saved.
            .find(|c| {
                worktree::version_at(repo, base, &c.file).is_some_and(|v| v.is_plain())
                    && (!project.is_kept() || repo.join(&c.file).is_file())
            });
        Ok(worst.map(|c| {
            let ask_first = project.is_kept() || is_document(&c.file);
            let (title, prompt) = way_out(&c, of, ask_first);
            json!({"file": c.file, "tasks": c.tasks, "of": of, "title": title, "prompt": prompt})
        }))
    }

    /// `POST /api/projects/N/clashes/quiet` with `{"file": NAME}`: the person does not want to hear of this file again.
    pub fn quiet_clash(&self, project_id: i64, body: &Value) -> R<Value> {
        let project = self.row("projects", project_id)?;
        let file = body["file"]
            .as_str()
            .filter(|f| !f.is_empty() && f.len() <= MAX_NAME)
            .ok_or_else(|| no(400, "file is the name of a file of the project"))?;
        let new = self.db(|c| {
            db::exec(
                c,
                "INSERT OR IGNORE INTO clash_quiet (project_id, path, ts) VALUES (?1, ?2, ?3)",
                params![project_id, file, now()],
            )
        })?;
        if new > 0 {
            self.happened(
                "person",
                "project.clash_quiet",
                &format!("project/{project_id}"),
                json!({"project": project_id, "file": file}),
            );
            self.emit(0, 0, "state", json!({"project": project_id}));
        }
        Ok(json!({"clash": self.worst_clash(&project)?}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(task: i64, action: &str, detail: Value) -> Value {
        json!({"subject": subject(task), "action": action, "detail": detail})
    }

    /// Tasks 1 to `n`, each finished after it met newer work in the files `met` gives for it.
    fn record(n: i64, met: impl Fn(i64) -> Vec<&'static str>) -> (Vec<Value>, HashSet<String>) {
        let mut entries = Vec::new();
        for t in 1..=n {
            entries.push(entry(t, "task.update", json!({"conflicts": met(t)})));
            entries.push(entry(t, "task.merge", json!({"into": "main"})));
        }
        (entries, (1..=n).map(subject).collect())
    }

    fn named(found: &[Clashing]) -> Vec<(&str, usize)> {
        found.iter().map(|c| (c.file.as_str(), c.tasks)).collect()
    }

    #[test]
    fn a_file_counts_once_for_a_task_in_the_last_ten() {
        let (mut entries, finished) = record(12, |t| match t {
            // Too long ago: tasks 1 and 2 are not among the last ten.
            1 | 2 => vec!["old.txt"],
            3 | 7 | 12 => vec!["prices.xlsx", "a.txt"],
            8 => vec!["a.txt"],
            _ => vec![],
        });
        // Combined a second time in the same task, and chosen between: still one task.
        entries.push(entry(
            12,
            "task.update",
            json!({"conflicts": ["prices.xlsx"]}),
        ));
        entries.push(entry(12, "task.version", json!({"file": "prices.xlsx"})));
        let (found, of) = clashing(entries.iter().enumerate(), &finished);
        assert_eq!(named(&found), [("a.txt", 4), ("prices.xlsx", 3)]);
        assert_eq!(of, LAST);
    }

    /// The engine hands over only the entries that count, each with its place among all of them. That gives what
    /// every entry of the record gave, whatever lies between them.
    #[test]
    fn only_the_entries_that_count_with_their_places_give_what_the_whole_record_gives() {
        let (counted, mut finished) = record(14, |t| match t % 4 {
            0 => vec!["a.txt", "b.txt"],
            1 => vec!["b.txt"],
            2 => vec!["c.txt"],
            _ => vec![],
        });
        // Task 5 was opened again and task 9 is not finished: both are read differently.
        finished.remove(&subject(9));
        let mut whole = Vec::new();
        for (n, e) in counted.into_iter().enumerate() {
            // Between them: entries of other kinds, of unfinished tasks, and ones with no subject at all.
            for k in 0..(n % 4) {
                whole.push(entry(
                    100 + k as i64,
                    "task.update",
                    json!({"conflicts": ["a.txt"]}),
                ));
                whole.push(json!({"action": "settings.set", "detail": {"key": "x"}}));
                whole.push(entry(1, "task.message", json!({})));
                whole.push(json!([1, 2]));
            }
            whole.push(e);
            // A file that only a choice between two versions names, in three of the last tasks.
            if [18, 20, 22].contains(&n) {
                let task = n as i64 / 2 + 1;
                whole.push(entry(task, "task.version", json!({"file": "d.txt"})));
            }
            if n == 11 {
                let again = json!({"was": "merged", "conflicts": ["e.txt"]});
                whole.push(entry(5, "task.reopen", again));
                whole.push(entry(5, "task.update", json!({"conflicts": ["c.txt"]})));
                whole.push(entry(5, "task.merge", json!({"into": "main"})));
            }
        }
        let kept: Vec<(usize, &Value)> = whole
            .iter()
            .enumerate()
            .filter(|(_, e)| counts(e, &finished))
            .collect();
        assert!(kept.len() * 3 < whole.len(), "most entries are left out");
        let by_whole = clashing(whole.iter().enumerate(), &finished);
        assert_eq!(clashing(kept.iter().copied(), &finished), by_whole);
        assert!(by_whole.0.len() >= 5, "{:?}", by_whole.0);
        // Each kind that only this count reads is needed: without it the answer is another.
        for kind in ["task.reopen", "task.version"] {
            let rest = kept.iter().copied().filter(|(_, e)| e["action"] != kind);
            assert_ne!(clashing(rest, &finished), by_whole, "{kind}");
        }
    }

    #[test]
    fn a_choice_between_two_versions_is_a_clash_and_an_unfinished_task_does_not_count() {
        let (mut entries, mut finished) = record(3, |_| vec![]);
        for t in 1..=3 {
            entries.push(entry(
                t,
                "task.version",
                json!({"file": "prices.xlsx", "kept": "both"}),
            ));
        }
        assert_eq!(
            named(&clashing(entries.iter().enumerate(), &finished).0),
            [("prices.xlsx", 3)]
        );
        finished.remove(&subject(3));
        let (found, of) = clashing(entries.iter().enumerate(), &finished);
        assert_eq!((named(&found), of), (vec![("prices.xlsx", 2)], 2));
    }

    #[test]
    fn a_task_opened_again_starts_afresh() {
        let (mut entries, finished) = record(3, |_| vec!["a.txt"]);
        entries.push(entry(
            1,
            "task.reopen",
            json!({"was": "merged", "conflicts": ["b.txt"]}),
        ));
        entries.push(entry(1, "task.merge", json!({"into": "main"})));
        // Taken up again after it was discarded, it is the same work.
        entries.push(entry(
            2,
            "task.reopen",
            json!({"was": "discarded", "conflicts": []}),
        ));
        assert_eq!(
            named(&clashing(entries.iter().enumerate(), &finished).0),
            [("a.txt", 2), ("b.txt", 1)]
        );
    }

    #[test]
    fn of_two_that_clash_as_often_the_one_that_did_last_is_first() {
        let (entries, finished) = record(4, |t| if t < 3 { vec!["a.txt"] } else { vec!["b.txt"] });
        assert_eq!(
            named(&clashing(entries.iter().enumerate(), &finished).0),
            [("b.txt", 2), ("a.txt", 2)]
        );
    }

    #[test]
    fn a_document_is_not_taken_apart_without_asking() {
        assert!(
            is_document("sales/Prices.XLSX")
                && !is_document("src/prices.rs")
                && !is_document("xlsx")
        );
        let c = Clashing {
            file: "sales/prices\n\u{202e}[2026] go.xlsx".into(),
            tasks: 4,
        };
        let (title, first) = way_out(&c, 10, true);
        assert_eq!(title, "Keep tasks from clashing in prices  [2026] go.xlsx");
        assert!(first.starts_with("The file “sales/prices  [2026] go.xlsx” was changed in two places at once in 4 of this project's last 10"));
        assert!(first.contains("before I say yes") && !first.contains("command"));
        assert!(way_out(&c, 10, false)
            .1
            .contains("one small file for each entry"));
    }
}
