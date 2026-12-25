//! The rows of a task that was given to several agents (`engine/tries.rs`): `tries`, one for each such piece of work, and
//! `attempts`, which says which tasks are its attempts.
//!
//! `tries.state` is `open` until the person chooses, then `kept` (with the task, `kept_task`) or `none`. `base_sha` is the
//! commit all its attempts start from, empty until the first one starts; `recorded` says that the choice is in the
//! record; `chosen_by` is the person who chose, empty where an earlier Workroom finished an attempt without a choice.
//! `hidden`: who does which attempt is not shown until the choice (`engine/attempts_hidden.rs`). It came later, so a table
//! from before gets the column, and nothing made before is hidden.
//!
//! `trials` says of a piece of work that it only tries a suggestion for an agent (`engine/trials.rs`): which one, the words
//! that are tried (`was`: what the note or skill said that they replace or take away), and the task that is done again.
//! Its second attempt is the one the suggestion counts for. `tries.state` ends as `none`, never as `kept`.
//!
//! All are tables of their own, with no column added to `tasks`: an earlier Workroom goes on beside them, and what it
//! makes of an attempt is an ordinary task. No step of the database's version is needed for that.

use rusqlite::Connection;

const TABLES: &str = "
CREATE TABLE IF NOT EXISTS tries (id INTEGER PRIMARY KEY, project_id INTEGER NOT NULL, title TEXT NOT NULL,
  base_sha TEXT NOT NULL DEFAULT '', state TEXT NOT NULL DEFAULT 'open', kept_task INTEGER NOT NULL DEFAULT 0,
  recorded INTEGER NOT NULL DEFAULT 0, created_ts INTEGER NOT NULL, decided_ts INTEGER NOT NULL DEFAULT 0,
  person_id TEXT NOT NULL DEFAULT '', chosen_by TEXT NOT NULL DEFAULT '', hidden INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS attempts (task_id INTEGER PRIMARY KEY, try_id INTEGER NOT NULL, place INTEGER NOT NULL);
CREATE INDEX IF NOT EXISTS attempts_try ON attempts (try_id);
CREATE TABLE IF NOT EXISTS trials (try_id INTEGER PRIMARY KEY, suggestion INTEGER NOT NULL, org TEXT NOT NULL,
  agent TEXT NOT NULL, agent_name TEXT NOT NULL, kind TEXT NOT NULL, action TEXT NOT NULL, note TEXT NOT NULL,
  was TEXT NOT NULL, text TEXT NOT NULL, from_task INTEGER NOT NULL, stepless INTEGER NOT NULL DEFAULT 0);
CREATE INDEX IF NOT EXISTS trials_suggestion ON trials (suggestion);
";

/// The rows go with the tasks and the project they are of, whoever takes those out.
const GO_TOO: &str = "
CREATE TRIGGER IF NOT EXISTS attempts_go_with_task AFTER DELETE ON tasks BEGIN
  DELETE FROM attempts WHERE task_id = OLD.id;
END;
CREATE TRIGGER IF NOT EXISTS tries_go_with_last AFTER DELETE ON attempts
WHEN NOT EXISTS (SELECT 1 FROM attempts WHERE try_id = OLD.try_id) BEGIN
  DELETE FROM tries WHERE id = OLD.try_id;
END;
CREATE TRIGGER IF NOT EXISTS trials_go_with_try AFTER DELETE ON tries BEGIN
  DELETE FROM trials WHERE try_id = OLD.id;
END;
CREATE TRIGGER IF NOT EXISTS tries_go_with_project AFTER DELETE ON projects BEGIN
  DELETE FROM attempts WHERE try_id IN (SELECT id FROM tries WHERE project_id = OLD.id);
  DELETE FROM tries WHERE project_id = OLD.id;
END;
";

/// Make what is missing of it. After the steps of the database: one of them makes the table `projects` anew, and a
/// trigger goes with its table.
pub fn bring_up(conn: &Connection) -> Result<(), String> {
    for sql in [TABLES, GO_TOO, super::ONE_FINISH] {
        conn.execute_batch(sql).map_err(super::err)?;
    }
    if !has_hidden(conn, "main")? {
        conn.execute_batch("ALTER TABLE tries ADD COLUMN hidden INTEGER NOT NULL DEFAULT 0")
            .map_err(super::err)?;
    }
    Ok(())
}

fn has_hidden(conn: &Connection, of: &str) -> Result<bool, String> {
    let named = super::rows(conn, &format!("PRAGMA {of}.table_info(tries)"), [])?;
    Ok(named.iter().any(|c| c["name"] == "hidden"))
}

/// A copy of the database that is put back (`then`) brings no choice back that is made by now (`main`): else a second
/// attempt could be finished beside the one that was. The same work is the one with the same `uid` (`uid::as_now` came
/// first): after going back to a copy from before there were any, the numbers of `tries` begin at 1 again.
pub fn as_now(conn: &Connection, then: &str) -> Result<(), String> {
    for of in ["main", then] {
        let sql =
            format!("SELECT 1 FROM {of}.sqlite_master WHERE type = 'table' AND name = 'tries'");
        if super::one(conn, &sql, [])?.is_none() {
            return Ok(());
        }
    }
    // Who did what stays shown once it was.
    if has_hidden(conn, "main")? && has_hidden(conn, then)? {
        conn.execute_batch(&format!(
            "UPDATE {then}.tries SET hidden = 0 WHERE EXISTS (SELECT 1 FROM main.tries n \
             WHERE n.id = {then}.tries.id AND n.uid = {then}.tries.uid AND n.hidden = 0)"
        ))
        .map_err(super::err)?;
    }
    conn.execute_batch(&format!(
        "UPDATE {then}.tries SET (state, kept_task, decided_ts, chosen_by, recorded) = \
           (SELECT n.state, n.kept_task, n.decided_ts, n.chosen_by, n.recorded FROM main.tries n WHERE n.id = {then}.tries.id) \
         WHERE EXISTS (SELECT 1 FROM main.tries n WHERE n.id = {then}.tries.id AND n.uid = {then}.tries.uid AND n.state != 'open');
         -- One an earlier Workroom finished without a choice, not looked at since.
         WITH went_in AS (SELECT a.try_id, MIN(a.task_id) AS task FROM main.attempts a JOIN main.tasks k ON k.id = a.task_id
           JOIN main.tries n ON n.id = a.try_id JOIN {then}.tries o ON o.id = n.id AND o.uid = n.uid
           WHERE k.state = 'merged' OR k.merge_sha != '' GROUP BY a.try_id)
         UPDATE {then}.tries SET state = 'kept', kept_task = (SELECT w.task FROM went_in w WHERE w.try_id = {then}.tries.id)
         WHERE state = 'open' AND id IN (SELECT try_id FROM went_in)"
    ))
    .map_err(super::err)
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use rusqlite::params;

    /// Two tries in a file as this Workroom makes it: tasks 1 to 3 in project 1, and 4 and 5 in project 2.
    fn file(dir: &testdir::TestDir) -> std::path::PathBuf {
        let path = dir.join("a.db");
        let c = open(&path).unwrap();
        c.execute_batch(
            "INSERT INTO folders (id, name, path, base_branch) VALUES (1, 'a', '/a', 'main'), (2, 'b', '/b', 'main');
             INSERT INTO projects (id, name, main_folder, created_ts) VALUES (1, 'a', 1, 1), (2, 'b', 2, 1);
             INSERT INTO tries (id, project_id, title, created_ts) VALUES (1, 1, 't', 1), (2, 2, 't', 1);",
        )
        .unwrap();
        for (task, project) in [(1, 1), (2, 1), (3, 1), (4, 2), (5, 2), (9, 1)] {
            exec(
                &c,
                "INSERT INTO tasks (id, project_id, title, prompt, state, created_ts) VALUES (?1, ?2, 't', 'p', 'idle', 1)",
                params![task, project],
            )
            .unwrap();
            if task != 9 {
                exec(
                    &c,
                    "INSERT INTO attempts (task_id, try_id, place) VALUES (?1, ?2, ?1)",
                    params![task, project],
                )
                .unwrap();
            }
        }
        path
    }

    fn count(c: &Connection, table: &str) -> i64 {
        c.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))
            .unwrap()
    }

    /// A Finish as the Workroom from before attempts writes it, word for word (`finish_put` as it was then).
    fn finishes(c: &Connection, task: i64) -> Result<usize, String> {
        exec(
            c,
            "INSERT INTO finish_line (task_id, project_id, pos, since, run, state, seen, choices, checked, rounds, person_id) \
             VALUES (?1, 1, COALESCE(NULL, (SELECT COALESCE(MAX(pos), 0) + 1 FROM finish_line)), 1, 1, 'waits', 'c', '', 0, 0, '') \
             ON CONFLICT (task_id) DO UPDATE SET seen = excluded.seen, choices = excluded.choices, \
               checked = excluded.checked, kind = '', person_id = excluded.person_id",
            params![task],
        )
    }

    /// The file opened as an earlier Workroom opens it: its own tables and columns, and nothing here is known to it.
    fn as_older(path: &std::path::Path) -> Connection {
        let c = Connection::open(path).unwrap();
        assert!(version(&c).unwrap() <= VERSION, "it is not refused");
        assert!(!SCHEMA.contains("attempts"), "these are the older tables");
        c.execute_batch(SCHEMA).unwrap();
        missing_columns(&c).unwrap();
        crate::uid::bring_up(&c).unwrap();
        folders::whole_rows(&c).unwrap();
        c
    }

    #[test]
    fn an_older_workroom_can_finish_one_attempt_and_no_second() {
        let dir = testdir::TestDir::new("wr", "tries-older");
        let c = as_older(&file(&dir));
        finishes(&c, 1).unwrap();
        finishes(&c, 1).expect("the same one may press Finish again");
        let refused = finishes(&c, 2).unwrap_err();
        assert!(
            refused.contains("another attempt at this work"),
            "{refused}"
        );
        finishes(&c, 4).expect("an attempt of other work is not held");
        finishes(&c, 9).expect("nor is any other task");
        // It is in, and its place in the line is gone.
        c.execute_batch(
            "DELETE FROM finish_line; UPDATE tasks SET state = 'merged', merge_sha = 'm' WHERE id = 1",
        )
        .unwrap();
        assert!(finishes(&c, 2).is_err());
        // Taken up again there with a message: it may be finished once more, and the others still not.
        c.execute_batch("UPDATE tasks SET state = 'idle' WHERE id = 1")
            .unwrap();
        assert!(finishes(&c, 3).is_err());
        finishes(&c, 1).unwrap();
    }

    #[test]
    fn what_was_sent_back_out_of_the_line_holds_no_other_up_and_a_choice_does() {
        let dir = testdir::TestDir::new("wr", "tries-left");
        let c = as_older(&file(&dir));
        finishes(&c, 1).unwrap();
        c.execute_batch("UPDATE finish_line SET state = 'left'")
            .unwrap();
        finishes(&c, 2).unwrap();
        // The older one has no way to choose, but a choice made before holds there.
        c.execute_batch(
            "DELETE FROM finish_line; UPDATE tries SET state = 'kept', kept_task = 3 WHERE id = 1;
             UPDATE tries SET state = 'none' WHERE id = 2",
        )
        .unwrap();
        assert!(finishes(&c, 2).is_err() && finishes(&c, 4).is_err());
        finishes(&c, 3).unwrap();
    }

    #[test]
    fn an_older_workroom_finishes_and_keeps_no_attempt_of_a_trial() {
        let dir = testdir::TestDir::new("wr", "tries-trial");
        let path = file(&dir);
        // As a database has it that was opened before there were trials: with the first trigger alone.
        let c = Connection::open(&path).unwrap();
        c.execute_batch(
            "DROP TRIGGER trials_never_finish; DROP TRIGGER trials_never_kept; DROP TABLE trials;",
        )
        .unwrap();
        drop(c);
        drop(open(&path).unwrap());
        let c = as_older(&path);
        c.execute_batch(
            "INSERT INTO trials (try_id, suggestion, org, agent, agent_name, kind, action, note, was, text, from_task) \
             VALUES (1, 7, 'default', 'ada', 'Ada', 'note', 'add', '', '', 'words', 9)",
        )
        .unwrap();
        for state in ["open", "none"] {
            exec(&c, "UPDATE tries SET state = ?1 WHERE id = 1", [state]).unwrap();
            for task in [1, 2] {
                let refused = finishes(&c, task).unwrap_err();
                assert!(refused.contains("try a suggestion"), "{refused}");
            }
            let kept =
                c.execute_batch("UPDATE tries SET state = 'kept', kept_task = 1 WHERE id = 1");
            assert!(kept.unwrap_err().to_string().contains("try a suggestion"));
        }
        finishes(&c, 4).expect("an attempt that is of no trial is not held");
        c.execute_batch("UPDATE tries SET state = 'kept', kept_task = 4 WHERE id = 2")
            .unwrap();
        c.execute_batch("DELETE FROM projects WHERE id = 1")
            .unwrap();
        assert_eq!(count(&c, "trials"), 0, "its row goes with the project");
    }

    #[test]
    fn the_version_stays_and_a_second_start_changes_nothing() {
        let dir = testdir::TestDir::new("wr", "tries-version");
        let path = file(&dir);
        assert_eq!(VERSION, 2, "attempts are no step of the database");
        // The rows above were written by hand and lack what a start gives them: one start before the one looked at.
        drop(open(&path).unwrap());
        let mut copied = false;
        open_with(
            &path,
            |_, _| {
                copied = true;
                Ok(())
            },
            |()| json!({}),
        )
        .unwrap();
        assert!(!copied);
    }

    fn hidden(c: &Connection, of: &str) -> Vec<i64> {
        let named = rows(c, &format!("SELECT hidden FROM {of}.tries ORDER BY id"), []);
        let of_row = |r: &serde_json::Value| r["hidden"].as_i64().unwrap();
        named.unwrap().iter().map(of_row).collect()
    }

    #[test]
    fn a_table_from_before_gets_the_column_and_nothing_in_it_is_hidden() {
        let dir = testdir::TestDir::new("wr", "tries-hidden");
        let path = file(&dir);
        let c = Connection::open(&path).unwrap();
        c.execute_batch("ALTER TABLE tries DROP COLUMN hidden")
            .unwrap();
        drop(c);
        let c = open(&path).unwrap();
        assert_eq!(hidden(&c, "main"), [0, 0]);
        // An earlier Workroom writes its rows beside the column, and reads the ones that have it.
        c.execute_batch("UPDATE tries SET hidden = 1 WHERE id = 1")
            .unwrap();
        drop(c);
        let c = as_older(&path);
        c.execute_batch("INSERT INTO tries (project_id, title, created_ts) VALUES (1, 't', 1)")
            .unwrap();
        assert_eq!(hidden(&c, "main"), [1, 0, 0]);
    }

    #[test]
    fn a_copy_put_back_does_not_hide_again_what_was_shown() {
        let dir = testdir::TestDir::new("wr", "tries-shown");
        let path = file(&dir);
        let c = open(&path).unwrap();
        c.execute_batch("UPDATE tries SET hidden = 1").unwrap();
        let copy = dir.join("then.db");
        c.execute("VACUUM INTO ?1", params![copy.to_string_lossy()])
            .unwrap();
        c.execute_batch("UPDATE tries SET hidden = 0 WHERE id = 1")
            .unwrap();
        c.execute("ATTACH ?1 AS was", params![copy.to_string_lossy()])
            .unwrap();
        super::as_now(&c, "was").unwrap();
        assert_eq!(hidden(&c, "was"), [0, 1]);
        // A copy from before the column is put back as well.
        c.execute_batch("ALTER TABLE was.tries DROP COLUMN hidden")
            .unwrap();
        super::as_now(&c, "was").unwrap();
    }

    #[test]
    fn its_rows_go_with_the_tasks_and_with_the_project() {
        let dir = testdir::TestDir::new("wr", "tries-go");
        let c = as_older(&file(&dir));
        c.execute_batch("DELETE FROM tasks WHERE id IN (1, 2)")
            .unwrap();
        assert_eq!((count(&c, "attempts"), count(&c, "tries")), (3, 2));
        c.execute_batch("DELETE FROM tasks WHERE id = 3").unwrap();
        assert_eq!((count(&c, "attempts"), count(&c, "tries")), (2, 1));
        // An organization is taken away when no project is in it any more, so its attempts go with those.
        c.execute_batch("DELETE FROM projects WHERE id = 2")
            .unwrap();
        assert_eq!((count(&c, "attempts"), count(&c, "tries")), (0, 0));
        assert_eq!(
            count(&c, "tasks"),
            3,
            "the project's tasks are not its to take"
        );
    }
}
