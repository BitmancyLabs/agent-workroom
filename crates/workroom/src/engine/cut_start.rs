//! A start makes the task's folder and then writes down where it is. Where Workroom ends between the two, or the write
//! fails on a full disk, the folder lies where the next start wants to make it, and no row knows of it. Also a backup that
//! is put back gives a task a number again whose folder is there from before. Such a folder makes way here, as a finished
//! task's copy does (`tidy.rs`): it is taken away, with its branch, where the project has all that is in it, and else it
//! is set aside whole, and the conversation says where.
//!
//! Area: Finish.

use super::part_copies::has_worktree;
use super::*;

/// The copies of a task that somebody makes now ([`Engine::makes_copies`]).
pub(super) struct Making<'a>(&'a Engine, i64);

impl Drop for Making<'_> {
    fn drop(&mut self) {
        let mut making = lock(&self.0.starting.copies_made);
        if let Some(n) = making.get_mut(&self.1) {
            *n -= 1;
            if *n == 0 {
                making.remove(&self.1);
            }
        }
    }
}

impl Engine {
    /// The task's copies are made from here on, and written down before what this gives is dropped.
    pub(super) fn makes_copies(&self, task_id: i64) -> Making<'_> {
        *lock(&self.starting.copies_made).entry(task_id).or_insert(0) += 1;
        Making(self, task_id)
    }

    /// Where the copy of a task, or of its part, is made.
    pub(super) fn copy_goes_to(&self, id: i64) -> PathBuf {
        self.home.join("worktrees").join(format!("t{id}"))
    }

    /// Before the copy of `task`, or of a part, is made: what a start that was cut left in its place makes way. Not a
    /// folder that a row names, nor one that another start of the task makes right now. `makers`: how many may make the
    /// task's copies now, the caller included.
    pub(super) fn cut_start_makes_way(&self, task: &Value, makers: usize) -> R<()> {
        let id = task["id"].as_i64().unwrap_or(0);
        let at = self.copy_goes_to(id);
        let project = self.row("projects", task["project_id"].as_i64().unwrap_or(0))?;
        let (repo, base) = (Path::new(project.folder()), project.base_branch());
        if at.symlink_metadata().is_err() {
            worktree::forget_gone(repo, &at);
            return Ok(());
        }
        let of = task["part_of"].as_i64().filter(|of| *of != 0).unwrap_or(id);
        // In this order: who makes one writes its row before they are done.
        if !at.is_dir()
            || lock(&self.starting.copies_made)
                .get(&of)
                .copied()
                .unwrap_or(0)
                > makers
        {
            return Ok(());
        }
        let place = at.to_string_lossy();
        let named = self.db(|c| {
            db::one(
                c,
                "SELECT id FROM tasks WHERE worktree = ?1",
                params![place.as_ref()],
            )
        })?;
        if named.is_some() {
            return Ok(());
        }
        let branch = worktree::branch_at(&at).filter(|_| worktree::is_worktree(&at));
        // The row it would have had. Nothing shows a change of it, so its last commit need not be kept.
        let copy = json!({"id": id, "part_of": task["part_of"], "project_id": task["project_id"], "worktree": place,
            "branch": branch, "head_sha": "none", "before_start": true});
        self.make_way(&copy)?;
        if let Some(head) = on_no_branch(&at, repo, base) {
            let why = format!("it was there before this start, and its last commit {head} is on no branch of its own and not in {base}");
            self.set_copy_aside(&copy, Some(&why))
                .map_err(|e| no(409, e))?;
        }
        if let Err(e) = worktree::take_as_made(&at) {
            eprintln!(
                "workroom: {} was half made, and can't be compared: {e}",
                at.display()
            );
        }
        let tidied = self.tidy_merged(&copy, repo, base);
        if at.is_dir() {
            let kept = tidied.kept.as_deref().unwrap_or("it is still in use");
            let why = format!("it was there before this start, and {kept}");
            self.set_copy_aside(&copy, Some(&why))
                .map_err(|e| no(409, e))?;
        }
        let Some(branch) = branch else {
            return Ok(());
        };
        let gone = worktree::remove_branch_if_held(repo, &branch, base).unwrap_or(false);
        if !gone && worktree::branch_exists(repo, &branch) {
            let text = format!("A folder was there already where this task's was to go. Its commits are not in {base}, and stay in the project on the branch {branch}.");
            self.emit(of, 0, "note", json!({ "text": text }));
        }
        Ok(())
    }

    /// The task is discarded, and was never started, or only as far as that: nothing of such a start stays behind.
    pub(super) fn no_cut_start_stays(&self, task: &Value) {
        let parts = self.parts_of(task["id"].as_i64().unwrap_or(0));
        for copy in parts.unwrap_or_default().iter().chain([task]) {
            if has_worktree(copy) || copy["worktree"] != "" {
                continue;
            }
            if let Err(e) = self.cut_start_makes_way(copy, 0) {
                eprintln!(
                    "workroom: what a start of task {} left could not be taken away: {}",
                    copy["id"], e.text
                );
            }
        }
    }
}

/// The commit that a folder with no branch of its own is at, where the base branch does not hold it: nothing in the
/// project would name it once the folder is gone.
fn on_no_branch(at: &Path, repo: &Path, base: &str) -> Option<String> {
    if !worktree::is_worktree(at) || worktree::branch_at(at).is_some() {
        return None;
    }
    let head = worktree::head(at).ok()?;
    let held = worktree::is_ancestor(repo, &head, base).unwrap_or(false);
    (!held).then_some(head)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::finish_line::tests::{place, Place};

    /// A task that was never started.
    fn new_task(p: &Place) -> i64 {
        let sql = "INSERT INTO tasks (project_id, title, prompt, state, created_ts) VALUES (?1, 't', 'p', 'new', 1)";
        p.e.db(|c| db::insert(c, sql, params![p.project])).unwrap()
    }

    /// A start of the task whose folder `of` is made, and whose row cannot be written, as on a full disk.
    fn cut(p: &Place, task: i64, of: i64) -> PathBuf {
        let run = |sql: &str| {
            p.e.db(|c| c.execute_batch(sql).map_err(|e| e.to_string()))
                .unwrap()
        };
        run(&format!(
            "CREATE TRIGGER full BEFORE UPDATE OF worktree ON tasks WHEN NEW.id = {of} \
             BEGIN SELECT RAISE(ABORT, 'database or disk is full'); END"
        ));
        assert!(p.e.worktree_and_session(task, "person").is_err());
        run("DROP TRIGGER full");
        let left = p.e.copy_goes_to(of);
        assert!(left.is_dir() && p.e.row("tasks", of).unwrap()["worktree"] == "");
        left
    }

    fn branches(p: &Place) -> Vec<String> {
        let project = p.e.project(p.project).unwrap();
        ["", "-2"]
            .map(|n| format!("workroom/t1-t{n}"))
            .into_iter()
            .filter(|b| worktree::branch_exists(Path::new(project.folder()), b))
            .collect()
    }

    fn aside(p: &Place) -> Vec<PathBuf> {
        let there = std::fs::read_dir(p.dir.join("home/unreadable-copies"));
        there
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .collect()
    }

    fn told(p: &Place, task: i64) -> String {
        let sql = "SELECT data FROM events WHERE task_id = ?1 AND kind = 'note'";
        json!(p.e.db(|c| db::rows(c, sql, params![task])).unwrap()).to_string()
    }

    #[test]
    fn a_start_cut_between_the_folder_and_its_row_can_be_pressed_again() {
        for kept in [false, true] {
            let p = place(if kept { "cut-start-kept" } else { "cut-start" }, kept);
            let task = new_task(&p);
            let left = cut(&p, task, task);
            cut(&p, task, task);
            p.e.worktree_and_session(task, "person").unwrap();
            let row = p.e.row("tasks", task).unwrap();
            assert_eq!(row["worktree"], left.to_string_lossy().as_ref());
            assert!(worktree::is_worktree(&left));
            // Nothing of the two that were cut is left, and nothing is said of them.
            assert_eq!(branches(&p), [row["branch"].as_str().unwrap()]);
            assert!(aside(&p).is_empty() && !told(&p, task).contains("set aside"));
        }
    }

    #[test]
    fn what_lies_in_such_a_folder_is_kept() {
        let p = place("cut-start-files", false);
        let task = new_task(&p);
        let left = cut(&p, task, task);
        std::fs::write(left.join("mine.txt"), "mine\n").unwrap();
        p.e.worktree_and_session(task, "person").unwrap();
        assert!(worktree::is_worktree(&left) && !left.join("mine.txt").exists());
        let there = aside(&p);
        assert_eq!(
            std::fs::read_to_string(there[0].join("mine.txt")).unwrap(),
            "mine\n"
        );
        assert!(told(&p, task).contains(&*there[0].to_string_lossy()));
        assert_eq!((there.len(), branches(&p).len()), (1, 1));
    }

    /// A backup that was put back gives the number of a later task again.
    #[test]
    fn commits_in_such_a_folder_stay_on_their_branch() {
        let p = place("cut-start-commits", false);
        let task = new_task(&p);
        let left = cut(&p, task, task);
        std::fs::write(left.join("a.txt"), "work\n").unwrap();
        worktree::commit_all(&left, "work", "test").unwrap();
        p.e.worktree_and_session(task, "person").unwrap();
        assert_eq!(
            std::fs::read_to_string(left.join("a.txt")).unwrap(),
            "one\n"
        );
        assert_eq!(branches(&p).len(), 2);
        assert!(told(&p, task).contains("stay in the project on the branch workroom/t1-t."));
        assert!(aside(&p).is_empty());
    }

    /// git is ended with Workroom while it makes the folder: it leaves half the files, and a lock on the place.
    #[test]
    fn a_folder_that_git_was_ended_in_making_makes_way_too() {
        for gone in [false, true] {
            let p = place(
                if gone {
                    "cut-start-gone"
                } else {
                    "cut-start-half"
                },
                false,
            );
            let task = new_task(&p);
            let left = cut(&p, task, task);
            let entry = p.dir.join("project/.git/worktrees/t1");
            std::fs::write(entry.join("locked"), "initializing\n").unwrap();
            std::fs::remove_file(entry.join("index")).unwrap();
            std::fs::remove_file(left.join("a.txt")).unwrap();
            if gone {
                std::fs::remove_dir_all(&left).unwrap();
            }
            p.e.worktree_and_session(task, "person").unwrap();
            assert!(left.join("a.txt").is_file());
        }
    }

    #[test]
    fn a_folder_that_a_row_names_or_somebody_makes_now_is_left_alone() {
        let p = place("cut-start-named", false);
        let task = new_task(&p);
        let left = cut(&p, task, task);
        let other = new_task(&p);
        let named = |by: &str| {
            let sql = "UPDATE tasks SET worktree = ?1 WHERE id = ?2";
            p.e.db(|c| db::exec(c, sql, params![by, other])).unwrap();
        };
        named(&left.to_string_lossy());
        let refused = || p.e.worktree_and_session(task, "person").unwrap_err().text;
        assert!(refused().contains("already exists"));
        named("");
        let making = p.e.makes_copies(task);
        assert!(refused().contains("already exists"));
        assert!(worktree::is_worktree(&left));
        drop(making);
        p.e.worktree_and_session(task, "person").unwrap();
        assert!(lock(&p.e.starting.copies_made).is_empty());
    }

    #[test]
    fn the_folder_of_a_part_makes_way_as_the_tasks_own_does() {
        let p = place("cut-start-part", false);
        let docs = p.dir.join("docs");
        std::fs::create_dir(&docs).unwrap();
        std::fs::write(docs.join("d.txt"), "one\n").unwrap();
        for args in [&["init", "-q", "-b", "main"][..], &["add", "-A"]] {
            let ran = Command::new("git").current_dir(&docs).args(args).status();
            assert!(ran.unwrap().success());
        }
        worktree::commit_all(&docs, "first", "test").unwrap();
        let other =
            p.e.db(|c| project_folder::for_a_test(c, "docs", &docs.to_string_lossy()))
                .unwrap();
        p.e.set_together(p.project, &json!({ "projects": [other] }))
            .unwrap();
        let task = new_task(&p);
        p.e.make_parts(task, &[other]).unwrap();
        let part = p.e.parts_of(task).unwrap()[0]["id"].as_i64().unwrap();
        cut(&p, task, part);
        p.e.worktree_and_session(task, "person").unwrap();
        assert!(has_worktree(&p.e.row("tasks", part).unwrap()));
    }

    #[test]
    fn a_discard_takes_it_away_too() {
        let p = place("cut-start-discard", false);
        let task = new_task(&p);
        let left = cut(&p, task, task);
        p.e.discard(task).unwrap();
        assert!(!left.exists() && branches(&p).is_empty());
    }

    #[test]
    fn commits_on_no_branch_keep_such_a_folder() {
        let p = place("cut-start-detached", false);
        let task = new_task(&p);
        let left = cut(&p, task, task);
        let git = |args: &[&str]| {
            let ran = Command::new("git").current_dir(&left).args(args).status();
            assert!(ran.unwrap().success());
        };
        git(&["checkout", "-q", "--detach"]);
        std::fs::write(left.join("a.txt"), "work\n").unwrap();
        worktree::commit_all(&left, "work", "test").unwrap();
        let head = worktree::head(&left).unwrap();
        p.e.worktree_and_session(task, "person").unwrap();
        let there = aside(&p);
        let text = std::fs::read_to_string(there[0].join("a.txt")).unwrap();
        assert_eq!((there.len(), &*text), (1, "work\n"));
        assert!(told(&p, task).contains(&head[..10]));
        // One whose commit the project has is taken away.
        let other = new_task(&p);
        let left = cut(&p, other, other);
        let ran = Command::new("git")
            .current_dir(&left)
            .args(["checkout", "-q", "--detach"])
            .status();
        assert!(ran.unwrap().success());
        p.e.worktree_and_session(other, "person").unwrap();
        assert_eq!(aside(&p).len(), 1);
    }

    /// git was ended while it wrote the files: what is there is the project's, but for what somebody put there.
    #[test]
    fn a_folder_with_half_the_files_goes_and_says_nothing() {
        for own in [false, true] {
            let p = place(
                if own {
                    "cut-start-half-own"
                } else {
                    "cut-start-half-all"
                },
                false,
            );
            let task = new_task(&p);
            let left = cut(&p, task, task);
            let entry = p.dir.join("project/.git/worktrees/t1");
            std::fs::write(entry.join("locked"), "initializing\n").unwrap();
            std::fs::rename(entry.join("index"), entry.join("index.lock")).unwrap();
            std::fs::remove_file(left.join("a.txt")).unwrap();
            if own {
                std::fs::write(left.join("mine.txt"), "mine\n").unwrap();
            }
            p.e.worktree_and_session(task, "person").unwrap();
            assert_eq!(aside(&p).len(), usize::from(own), "{}", told(&p, task));
            let why = "a file in it is not committed";
            assert_eq!(told(&p, task).contains(why), own, "{}", told(&p, task));
        }
    }

    #[test]
    fn a_folder_from_before_the_start_is_no_work_of_a_later_discard() {
        let p = place("cut-start-then-discard", false);
        let task = new_task(&p);
        let left = cut(&p, task, task);
        std::fs::write(left.join("mine.txt"), "mine\n").unwrap();
        let sid = p.e.worktree_and_session(task, "person").unwrap();
        std::fs::write(left.join("a.txt"), "work\n").unwrap();
        worktree::commit_all(&left, "work", "test").unwrap();
        let turn = "INSERT INTO turns (session_id, prompt, state, started_ts, ended_ts) VALUES (?1, 'p', 'done', 1, 2)";
        p.e.db(|c| db::exec(c, turn, params![sid])).unwrap();
        p.e.set_task(task, TaskState::Idle, "test");
        p.e.discard(task).unwrap();
        let note = told(&p, task);
        assert!(note.contains("Its worktree is removed"), "{note}");
        let said = p.e.reopen(task, "go on").unwrap().unwrap();
        assert!(said.contains("with the work it had then"), "{said}");
    }

    /// Later the task's own folder is gone, and the person goes on in a new copy.
    #[test]
    fn a_new_copy_does_not_take_such_a_folder_for_the_one_before_it() {
        let p = place("cut-start-new-copy", false);
        p.e.accept_consent(&crate::consent::hash(&p.e.facts()))
            .unwrap();
        let task = new_task(&p);
        let left = cut(&p, task, task);
        std::fs::write(left.join("mine.txt"), "mine\n").unwrap();
        p.e.worktree_and_session(task, "person").unwrap();
        p.e.set_task(task, TaskState::Idle, "test");
        std::fs::remove_dir_all(&left).unwrap();
        p.e.go_on_in_new_copy(task, &json!({"new_copy": true}))
            .unwrap();
        assert!(worktree::is_worktree(&left));
        let (told, there) = (told(&p, task), aside(&p));
        assert!(
            told.contains("goes on in a new copy") && there.len() == 1,
            "{told}"
        );
        assert!(!told.contains("Its folder from before is at"), "{told}");
    }
}
