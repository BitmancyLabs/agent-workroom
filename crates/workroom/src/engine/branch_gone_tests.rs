//! A discarded task whose branch was deleted, as the line of its Discard says how to, and that is written to again.

use super::super::finish_line::tests::{in_both, place, Place};
use super::*;

/// Git in the project: in a plain folder its history lies elsewhere.
fn git_in(p: &Place, args: &[&str]) {
    let mut git = Command::new("git");
    if p.is_kept() {
        git.arg("--git-dir").arg(p.dir.join("history.git"));
    }
    let ran = git
        .current_dir(p.dir.join("project"))
        .args(args)
        .output()
        .unwrap();
    assert!(ran.status.success(), "{args:?}: {ran:?}");
}

fn worked(p: &Place) -> i64 {
    let id = p.task("a.txt", "the work\n");
    p.set(
        "INSERT INTO turns (session_id, prompt, state, started_ts, ended_ts) \
         SELECT id, 'p', 'done', 1, 2 FROM sessions WHERE task_id = ?1",
        id,
    );
    let head = worktree::head(&copy_of(p, id)).unwrap();
    p.set(
        &format!("UPDATE tasks SET head_sha = '{head}' WHERE id = ?1"),
        id,
    );
    id
}

fn copy_of(p: &Place, id: i64) -> PathBuf {
    p.dir.join(format!("home/worktrees/t{id}"))
}

fn branch_of(p: &Place, id: i64) -> String {
    p.e.row("tasks", id).unwrap()["branch"]
        .as_str()
        .unwrap()
        .to_string()
}

/// The last note the person got.
fn note(p: &Place, id: i64) -> String {
    let sql = "SELECT data FROM events WHERE task_id = ?1 AND kind = 'note' AND json_extract(data, '$.reopened') = 1 \
               ORDER BY id DESC LIMIT 1";
    let row = p.e.db(|c| db::one(c, sql, params![id])).unwrap().unwrap();
    row["data"].as_str().unwrap().to_string()
}

fn starts_anew(p: &Place, id: i64, told: &str) {
    let tip = worktree::head(&copy_of(p, id)).unwrap();
    for said in [told, &note(p, id)] {
        assert!(!said.contains("with the work it had"), "{said}");
        assert!(
            said.contains("branch was deleted") || said.contains("was deleted after"),
            "{said}"
        );
        assert!(
            said.contains(&format!("starts again from main at {}", &tip[..10])),
            "{said}"
        );
    }
    let row = p.e.row("tasks", id).unwrap();
    assert_eq!(
        (&row["base_sha"], &row["head_sha"]),
        (&json!(tip), &json!(tip))
    );
}

#[test]
fn a_deleted_branch_is_told_and_the_change_counts_from_where_it_begins_now() {
    in_both("branch-gone", |p| {
        let id = worked(&p);
        p.e.discard(id).unwrap();
        git_in(&p, &["branch", "-D", &branch_of(&p, id)]);
        let told = p.e.reopen(id, "go on").unwrap().unwrap();
        assert_ne!(
            std::fs::read_to_string(copy_of(&p, id).join("a.txt")).unwrap(),
            "the work\n"
        );
        starts_anew(&p, id, &told);
    });
}

#[test]
fn a_branch_that_is_there_comes_back_with_its_work() {
    in_both("branch-there", |p| {
        let id = worked(&p);
        let base = p.e.row("tasks", id).unwrap()["base_sha"].clone();
        p.e.discard(id).unwrap();
        let told = p.e.reopen(id, "go on").unwrap().unwrap();
        assert!(
            told.contains("with the work it had then")
                && note(&p, id).contains("with the work it had when")
        );
        assert_eq!(
            std::fs::read_to_string(copy_of(&p, id).join("a.txt")).unwrap(),
            "the work\n"
        );
        assert_eq!(p.e.row("tasks", id).unwrap()["base_sha"], base);
    });
}

/// Workroom was stopped after the copy was made again and before that was written down.
#[test]
fn an_attempt_that_got_no_further_does_not_hide_it() {
    in_both("branch-gone-cut", |p| {
        let id = worked(&p);
        p.e.discard(id).unwrap();
        git_in(&p, &["branch", "-D", &branch_of(&p, id)]);
        let (task, project) = (
            p.e.row("tasks", id).unwrap(),
            p.e.row("projects", p.project).unwrap(),
        );
        p.e.copy_again(&task, &project).unwrap();
        let told = p.e.reopen(id, "go on").unwrap().unwrap();
        starts_anew(&p, id, &told);
    });
}

#[test]
fn a_merged_task_whose_branch_is_gone_lost_nothing() {
    let p = place("branch-gone-merged", false);
    let id = worked(&p);
    p.finish(id).unwrap();
    p.wait("it is in", || p.state(id) == "merged");
    let (wt, branch) = (copy_of(&p, id), branch_of(&p, id));
    if wt.exists() {
        p.e.take_worktree(&p.e.row("tasks", id).unwrap()).unwrap();
    }
    if worktree::branch_exists(&p.dir.join("project"), &branch) {
        git_in(&p, &["branch", "-D", &branch]);
    }
    let told = p.e.reopen(id, "go on").unwrap().unwrap();
    assert!(
        told.contains("was merged into main") && !told.contains("deleted"),
        "{told}"
    );
    assert!(!note(&p, id).contains("deleted"));
}

#[test]
fn a_part_whose_branch_was_deleted_is_named() {
    let p = place("branch-gone-part", false);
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
    let id = worked(&p);
    p.e.make_parts(id, &[other]).unwrap();
    let part = p.e.parts_of(id).unwrap()[0]["id"].as_i64().unwrap();
    let (wt, branch) = (copy_of(&p, part), format!("task/t{part}"));
    worktree::worktree_add(&docs, &wt, &branch, "main").unwrap();
    std::fs::write(wt.join("d.txt"), "two\n").unwrap();
    let old = worktree::head(&docs).unwrap();
    worktree::commit_all(&wt, "work", "test").unwrap();
    p.set(
        &format!("UPDATE tasks SET state = 'new', branch = '{branch}', worktree = '{}', base_sha = '{old}' WHERE id = ?1", wt.display()),
        part,
    );
    p.e.discard(id).unwrap();
    let ran = Command::new("git")
        .current_dir(&docs)
        .args(["branch", "-D", &branch])
        .status();
    assert!(ran.unwrap().success());
    std::fs::write(docs.join("d.txt"), "three\n").unwrap();
    worktree::commit_all(&docs, "later", "test").unwrap();
    let told = p.e.reopen(id, "go on").unwrap().unwrap();
    let tip = worktree::head(&docs).unwrap();
    let named = format!("In the project docs the branch {branch} was deleted");
    for said in [told, note(&p, id)] {
        // The task's own branch is there still.
        assert!(
            said.contains("with the work it had") && said.contains(&named),
            "{said}"
        );
        assert!(said.contains(&format!("main at {}", &tip[..10])), "{said}");
    }
    let row = p.e.row("tasks", part).unwrap();
    assert_eq!(
        (&row["base_sha"], &row["state"]),
        (&json!(tip), &json!("new"))
    );
}

/// The person merged the branch by hand and deleted it.
#[test]
fn work_that_the_base_branch_has_is_not_said_to_be_gone() {
    for later in [false, true] {
        let p = place(
            if later {
                "branch-merged-more"
            } else {
                "branch-merged"
            },
            false,
        );
        let id = worked(&p);
        let branch = branch_of(&p, id);
        git_in(&p, &["merge", "-q", "--ff-only", &branch]);
        if later {
            // Not committed, and so not merged: the Discard saves it on the branch.
            std::fs::write(copy_of(&p, id).join("a.txt"), "more\n").unwrap();
        }
        p.e.discard(id).unwrap();
        git_in(&p, &["branch", "-D", &branch]);
        let told = p.e.reopen(id, "go on").unwrap().unwrap();
        let text = std::fs::read_to_string(copy_of(&p, id).join("a.txt")).unwrap();
        assert_eq!(text, "the work\n");
        for said in [&told, &note(&p, id)] {
            assert_eq!(
                said.contains("main has all that was saved on it"),
                !later,
                "{said}"
            );
            assert_eq!(said.contains("had changed is not"), later, "{said}");
        }
        starts_anew(&p, id, &told);
    }
}
