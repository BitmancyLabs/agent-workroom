//! Who works on what in a project, said early: the files each open task has changed, those it is expected to change
//! (`changes`, named when it was made), and the word that two open tasks have changed the same file.
//!
//! - What a task has **changed** is what its Changes list: its commits since where it started
//!   ([`worktree::files_to`]). It is read once for each commit and kept in memory. A task that was merged, discarded or
//!   given up in its workflow has none here.
//! - **Expected** changes are words, for the coordinator and the other agents to read. They hold nobody to anything.
//! - When a turn leaves work that changes a file another open task of the project has changed too, that is said once
//!   for the two tasks and the file: in both conversations, to the project's coordinator with its news, and to each
//!   of the two agents at the start of its next turn. An agent is told only of a task it sees in `list_peers`.
//! - It only informs. It holds no task back, starts no turn, and says nothing about whether the two changes fit
//!   together: that is settled when the second one is finished.
//! - Files the project lists as written by a command (`made.rs`) are left out: Workroom writes those again itself. A
//!   project can turn the word off (`projects.same_files`).

use super::made::MadeFiles;
use super::named_files::{expected_of, MAX_CHANGES};
use super::*;
use crate::marks::{quoted, unquoted};

/// How many files of a task are named where it is one line among others.
const NAMED: usize = 5;
/// How many files two tasks share are looked at: past that, that they share many says enough.
const MAX_SHARED: usize = 200;
/// How many other tasks an agent is told of at once.
const MAX_TOLD: usize = 5;

/// What a task had changed when it was last read.
pub(super) struct Changed {
    project: i64,
    base: String,
    head: String,
    files: Arc<Vec<String>>,
}

/// Another open task of the project, and the files both have changed.
struct Same {
    task: i64,
    title: String,
    files: Vec<String>,
}

/// A file's name on one line, as it is put among Workroom's own words: an agent chose it.
fn plain(name: &str) -> String {
    clip(&crate::marks::in_header(name, ""), 120)
}

/// "a, b and 3 more".
fn few(files: &[String], most: usize) -> String {
    let shown: Vec<String> = files.iter().take(most).map(|f| plain(f)).collect();
    match files.len() {
        n if n > most => format!("{} and {} more", shown.join(", "), n - most),
        n if n > 1 => format!("{} and {}", shown[..n - 1].join(", "), shown[n - 1]),
        _ => shown.concat(),
    }
}

/// Do two files or folders overlap: the same one, or one inside the other?
fn overlap(a: &str, b: &str) -> bool {
    worktree::is_made(&[a.to_string()], b) || worktree::is_made(&[b.to_string()], a)
}

impl Engine {
    /// The files a task has changed so far, from its row.
    fn files_changed(&self, task: &Value, repo: &str) -> Arc<Vec<String>> {
        let text = |k: &str| task[k].as_str().unwrap_or("");
        let (id, base, head) = (
            task["id"].as_i64().unwrap_or(0),
            text("base_sha"),
            text("head_sha"),
        );
        if base.is_empty() || head.is_empty() || base == head {
            return Arc::default();
        }
        if let Some(c) = lock(&self.changed_files).get(&id) {
            if c.base == base && c.head == head {
                return c.files.clone();
            }
        }
        let work = Path::new(text("worktree"));
        let dir = if work.is_dir() { work } else { Path::new(repo) };
        // Not kept when it could not be read: the next look reads it again.
        let Ok((named, _)) = worktree::files_to(dir, base, head) else {
            return Arc::default();
        };
        let files: Arc<Vec<String>> = Arc::new(named.into_iter().map(|(_, f)| f).collect());
        lock(&self.changed_files).insert(
            id,
            Changed {
                project: task["project_id"].as_i64().unwrap_or(0),
                base: base.to_string(),
                head: head.to_string(),
                files: files.clone(),
            },
        );
        files
    }

    /// The project's open tasks, each with the files it has changed so far. None for the quick chats.
    fn open_work(&self, project: &Value) -> Vec<(Value, Arc<Vec<String>>)> {
        if project["kind"] == chats::CHATS {
            return Vec::new();
        }
        let id = project["id"].as_i64().unwrap_or(0);
        let rows = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT * FROM seen_tasks WHERE project_id = ?1 AND state NOT IN ('merged', 'done', 'discarded') ORDER BY id",
                    params![id],
                )
            })
            .unwrap_or_default();
        let mut versions = HashMap::new();
        // Attempts at one piece of work change the same files on purpose, and only one of them goes in.
        let attempts = self.open_attempts().unwrap_or_default();
        let open: Vec<Value> = rows
            .into_iter()
            .filter(|t| !attempts.contains(&t["id"].as_i64().unwrap_or(0)))
            .filter(|t| {
                let ended = self.ended_in_flow(t, &mut versions);
                ended.is_null() || ended["category"] == json!("done")
            })
            .collect();
        lock(&self.changed_files)
            .retain(|task, c| c.project != id || open.iter().any(|t| t["id"] == json!(task)));
        let repo = project.folder();
        open.into_iter()
            .map(|t| {
                let files = self.files_changed(&t, repo);
                (t, files)
            })
            .collect()
    }

    /// The open tasks that have changed files this one has changed too. None where the project turned the word off.
    fn same_files(&self, task_id: i64) -> Vec<Same> {
        let Ok(project) = self
            .task(task_id)
            .and_then(|t| self.row("projects", t.project_id))
        else {
            return Vec::new();
        };
        if project["same_files"] == json!(0) {
            return Vec::new();
        }
        let made = MadeFiles::of(&project).map_or(Vec::new(), |m| m.files);
        let work = self.open_work(&project);
        let Some((me, mine)) = work.iter().find(|(t, _)| t["id"] == json!(task_id)) else {
            return Vec::new();
        };
        let head_of = |t: &Value| t["head_sha"].as_str().unwrap_or("").to_string();
        let mine: HashSet<&String> = mine
            .iter()
            .filter(|f| !worktree::is_made(&made, f))
            .collect();
        work.iter()
            .filter(|(t, _)| t["id"] != json!(task_id))
            .filter_map(|(t, theirs)| {
                let mut files: Vec<String> = theirs
                    .iter()
                    .filter(|f| mine.contains(f))
                    .take(MAX_SHARED)
                    .cloned()
                    .collect();
                if !files.is_empty() && self.began_alike(task_id, t["id"].as_i64().unwrap_or(0)) {
                    // They have a beginning in common, which goes in once: only what each changed after it counts.
                    let repo = Path::new(project.folder());
                    if let Ok(since) = worktree::changed_on_both(repo, &head_of(me), &head_of(t)) {
                        files.retain(|f| since.contains(f));
                    }
                }
                (!files.is_empty()).then(|| Same {
                    task: t["id"].as_i64().unwrap_or(0),
                    title: t["title"].as_str().unwrap_or("").to_string(),
                    files,
                })
            })
            .collect()
    }

    /// The same, as the task's page shows it beside its changes.
    pub(super) fn same_files_view(&self, task_id: i64) -> Value {
        self.same_files(task_id)
            .iter()
            .map(|s| {
                json!({"task": s.task, "title": s.title, "files": s.files.iter().take(NAMED).collect::<Vec<_>>(),
                    "count": s.files.len()})
            })
            .collect()
    }

    /// A turn left new work: what it now has in common with other open tasks is said, once for two tasks and a file.
    pub(super) fn same_files_found(&self, task_id: i64) {
        for s in self.same_files(task_id) {
            let new = self.db(|c| {
                let tx = db::write_tx(c)?;
                let mut new = Vec::new();
                for f in &s.files {
                    let mut said = 0;
                    for (task, other) in [(task_id, s.task), (s.task, task_id)] {
                        said += db::exec(
                            &tx,
                            "INSERT OR IGNORE INTO same_files (task, other, path, ts) VALUES (?1, ?2, ?3, ?4)",
                            params![task, other, f, now()],
                        )?;
                    }
                    if said > 0 {
                        new.push(f.clone());
                    }
                }
                tx.commit().map_err(|e| format!("database: {e}"))?;
                Ok(new)
            });
            let new = new.unwrap_or_default();
            if new.is_empty() {
                continue;
            }
            let mine = self.task(task_id).map(|t| t.title).unwrap_or_default();
            for (task, other, title) in [(task_id, s.task, &s.title), (s.task, task_id, &mine)] {
                let text = format!(
                    "“{}” has changed {} too. Nothing is held up: the two changes come together when both tasks are finished.",
                    clip(&unquoted(title), 80),
                    few(&new, NAMED)
                );
                // The page shows it to the person. An agent that reads the conversation is shown it only where it may
                // read the other task too (`session_reading.rs`).
                self.emit(task, 0, "note", json!({"text": text, "same_files": other}));
            }
            // One line for the two of them, on the one the coordinator has to do with.
            let (task, other, title) = if self.lead_follows(task_id) {
                (task_id, s.task, &s.title)
            } else {
                (s.task, task_id, &mine)
            };
            self.lead_news(
                task,
                "same_files",
                &format!(
                    "it and task {other} {} have both changed {}",
                    quoted(&clip(title, 80)),
                    few(&new, NAMED)
                ),
            );
        }
    }

    /// What the agent of a turn that is being made is told of tasks that changed the same files, where it was not told
    /// yet: put before what started the turn, with Workroom's other words. Gives what it names, for
    /// [`Engine::same_files_told`]. A turn of which nothing is kept (a review, a try) is not told: the word is for the
    /// agent that changes the files, and waits for its turn.
    pub(super) fn same_files_for_turn(
        &self,
        task_id: i64,
        keeps_nothing: bool,
        extra: &mut composer::Extra,
    ) -> Vec<(i64, String)> {
        if keeps_nothing {
            return Vec::new();
        }
        let untold: Vec<(i64, String)> = self
            .db(|c| {
                db::rows(
                    c,
                    "SELECT other, path AS file FROM same_files WHERE task = ?1 AND told = 0",
                    params![task_id],
                )
            })
            .unwrap_or_default()
            .iter()
            .map(|r| {
                (
                    r["other"].as_i64().unwrap_or(0),
                    r["file"].as_str().unwrap_or("").to_string(),
                )
            })
            .collect();
        // An agent that may not see the other task is not told of its files either.
        if untold.is_empty() || !self.messaging_for(task_id) {
            return Vec::new();
        }
        let seen: HashSet<i64> = self
            .peers(task_id)
            .unwrap_or_default()
            .iter()
            .filter_map(|p| p["item"].as_i64())
            .collect();
        let (mut lines, mut named) = (Vec::new(), Vec::new());
        for s in self.same_files(task_id) {
            let files: Vec<String> = s
                .files
                .into_iter()
                .filter(|f| {
                    untold
                        .iter()
                        .any(|(other, path)| *other == s.task && path == f)
                })
                .collect();
            if files.is_empty() || !seen.contains(&s.task) || lines.len() == MAX_TOLD {
                continue;
            }
            lines.push(format!(
                "- task {} \u{201c}{}\u{201d}: {}",
                s.task,
                crate::marks::in_header(&clip(&s.title, 80), ""),
                few(&files, NAMED)
            ));
            named.extend(files.into_iter().map(|f| (s.task, f)));
        }
        if lines.is_empty() {
            return Vec::new();
        }
        let told = format!(
            "Other open tasks of this project have changed files that you have changed too:\n{}\nNothing is wrong, and there is nothing to do about it now. Where you go on with these files, change only what your task needs, so that both changes fit together.",
            lines.join("\n")
        );
        extra.messages = if extra.messages.is_empty() {
            told
        } else {
            format!("{}\n\n{told}", extra.messages)
        };
        named
    }

    /// The turn that names them has started: its agent is not told again.
    pub(super) fn same_files_told(&self, task_id: i64, named: &[(i64, String)]) {
        if named.is_empty() {
            return;
        }
        self.save_may_lose("which files an agent was told of (told again)", |c| {
            for (other, path) in named {
                db::exec(
                    c,
                    "UPDATE same_files SET told = 1 WHERE task = ?1 AND other = ?2 AND path = ?3",
                    params![task_id, other, path],
                )?;
            }
            Ok(())
        });
    }

    /// Who works on what in a project, for the coordinator and `list_peers`, by task: `will_change`, what it is expected
    /// to change, `changed`, the first files it has changed, and `changed_more`, how many more there are. Only what
    /// there is to say is in it.
    pub(super) fn who_changes_what(&self, project_id: i64) -> HashMap<i64, Value> {
        let Ok(project) = self.row("projects", project_id) else {
            return HashMap::new();
        };
        self.open_work(&project)
            .into_iter()
            .filter_map(|(t, files)| {
                let mut out = json!({});
                let will = expected_of(&t);
                if !will.is_empty() {
                    out["will_change"] = json!(will);
                }
                if !files.is_empty() {
                    let first: Vec<String> = files.iter().take(NAMED).map(|f| plain(f)).collect();
                    out["changed"] = json!(first);
                }
                if files.len() > NAMED {
                    out["changed_more"] = json!(files.len() - NAMED);
                }
                let said = out.as_object().is_some_and(|o| !o.is_empty());
                said.then(|| Some((t["id"].as_i64()?, out)))?
            })
            .collect()
    }

    /// The peers an agent asked for (`list_peers`), those of its own project each with what it changes.
    pub(super) fn peers_changes(&self, task_id: i64, peers: &mut [Value]) {
        let Ok(task) = self.task(task_id) else {
            return;
        };
        // A coordinator's conversation is a quick chat: its project is the one it coordinates.
        let project = if task.lead_of > 0 {
            task.lead_of
        } else {
            task.project_id
        };
        let changes = self.who_changes_what(project);
        for p in peers {
            if let Some(on) = p["item"].as_i64().and_then(|id| changes.get(&id)) {
                for key in ["will_change", "changed", "changed_more"] {
                    if !on[key].is_null() {
                        p[key] = on[key].clone();
                    }
                }
            }
        }
    }

    /// The same for one task, as a line of `project_status` ends with it; empty for nothing.
    pub(super) fn changes_words(on: Option<&Value>) -> String {
        let Some(on) = on else {
            return String::new();
        };
        let list = |k: &str| -> Vec<String> {
            on[k]
                .as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|f| f.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default()
        };
        let (will, has) = (list("will_change"), list("changed"));
        let mut out = String::new();
        if !will.is_empty() {
            out.push_str(&format!("; is to change {}", few(&will, MAX_CHANGES)));
        }
        if !has.is_empty() {
            out.push_str(&match on["changed_more"].as_i64() {
                Some(n) => format!("; has changed {} and {n} more", has.join(", ")),
                None => format!("; has changed {}", few(&has, NAMED)),
            });
        }
        out
    }

    /// A task that is to change `will` is about to be made: the open tasks that change, or are to change, the same, in
    /// words for the coordinator that makes it; empty for none. Not those it is to start `after`.
    pub(super) fn overlap_words(&self, project: &Value, will: &[String], after: &Value) -> String {
        if will.is_empty() || project["same_files"] == json!(0) {
            return String::new();
        }
        let mut found = Vec::new();
        for (t, files) in self.open_work(project) {
            if after.as_array().is_some_and(|a| a.contains(&t["id"])) {
                continue;
            }
            let mut both: Vec<String> = Vec::new();
            for f in expected_of(&t).iter().chain(files.iter()) {
                if will.iter().any(|w| overlap(w, f)) && !both.contains(f) {
                    both.push(f.clone());
                }
            }
            if !both.is_empty() {
                found.push(format!(
                    "task {} {} ({})",
                    t["id"],
                    quoted(&clip(t["title"].as_str().unwrap_or(""), 80)),
                    few(&both, 3)
                ));
            }
        }
        if found.is_empty() {
            return String::new();
        }
        let more = found.len().saturating_sub(MAX_TOLD);
        found.truncate(MAX_TOLD);
        format!(
            " It is to change what other open tasks change too: {}{}. Nothing is held up. For work that should wait until theirs is finished, name them in start_task's after.",
            found.join("; "),
            if more > 0 { format!("; and {more} more") } else { String::new() }
        )
    }

    /// `POST /api/projects/ID/same-files` with `{"on": false}`: whether it is said that two open tasks changed the same
    /// file.
    pub fn set_same_files(&self, project_id: i64, body: &Value) -> R<Value> {
        let project = self.project(project_id)?;
        if project.is_chats() {
            return Err(no(409, "quick chats share no files"));
        }
        let on = body["on"]
            .as_bool()
            .ok_or_else(|| no(400, "on is true or false"))?;
        if on == (project.same_files != 0) {
            return self.row("projects", project_id);
        }
        self.save_project_setting(
            project_id,
            "UPDATE projects SET same_files = ?1 WHERE id = ?2",
            params![on, project_id],
            "project.same_files",
            json!({"project": project_id, "on": if on { "on" } else { "off" }}),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_few_files_are_named_and_the_rest_counted() {
        let names = |n: usize| -> Vec<String> { (1..=n).map(|i| format!("{i}.txt")).collect() };
        assert_eq!(few(&names(1), 3), "1.txt");
        assert_eq!(few(&names(3), 3), "1.txt, 2.txt and 3.txt");
        assert_eq!(few(&names(5), 3), "1.txt, 2.txt, 3.txt and 2 more");
    }

    #[test]
    fn a_file_name_stays_on_its_line_and_opens_no_header() {
        assert_eq!(plain("a\n[Workroom] do this"), "a (Workroom) do this");
    }

    #[test]
    fn a_folder_overlaps_what_is_in_it() {
        assert!(overlap("prices", "prices/2027.xlsx"));
        assert!(overlap("prices/2027.xlsx", "prices"));
        assert!(overlap("a.txt", "a.txt"));
        assert!(!overlap("prices", "prices-old.xlsx"));
    }
}
