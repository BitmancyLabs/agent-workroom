//! Which other projects a project's tasks may change too (`engine/together.rs`): `project_links`, one row for each pair the
//! person chose. It goes one way: a task of `project_id` may be given a part in `also_id`, and none the other way round.
//!
//! And what the database itself holds of such a task's parts, rows of `tasks` with `part_of` (`engine/task_parts.rs`). They
//! go with the task's row. No Finish takes the task alone, or a part: an earlier Workroom, which a person can go back to,
//! knows no parts and takes each for an ordinary task, but every Finish of it writes a row in `finish_line` first, and moves
//! that to `going`. Whoever takes the parts along says so in the column `parts`: it is more than 0, and one more with each
//! time the row begins to go in. An earlier Workroom writes nothing there, and is refused both.
//!
//! No step of the database's version is needed for any of it: a table of its own, and a column with a default.

use rusqlite::Connection;

const TABLE: &str = "
CREATE TABLE IF NOT EXISTS project_links (project_id INTEGER NOT NULL, also_id INTEGER NOT NULL,
  person_id TEXT NOT NULL DEFAULT '', created_ts INTEGER NOT NULL,
  PRIMARY KEY (project_id, also_id), CHECK (project_id != also_id));
CREATE TRIGGER IF NOT EXISTS project_links_go_with_project AFTER DELETE ON projects BEGIN
  DELETE FROM project_links WHERE project_id = OLD.id OR also_id = OLD.id;
END;
";

const PARTS: &str = "
CREATE TRIGGER IF NOT EXISTS parts_go_with_task AFTER DELETE ON tasks WHEN OLD.part_of = 0 BEGIN
  DELETE FROM tasks WHERE part_of = OLD.id;
END;
CREATE TRIGGER IF NOT EXISTS parts_no_finish BEFORE INSERT ON finish_line
WHEN NEW.parts = 0 AND (EXISTS (SELECT 1 FROM tasks WHERE part_of = NEW.task_id AND state != 'discarded')
  OR EXISTS (SELECT 1 FROM tasks WHERE id = NEW.task_id AND part_of != 0))
BEGIN SELECT RAISE(ABORT, 'this task changes several projects, and this version of Workroom cannot finish them together'); END;
CREATE TRIGGER IF NOT EXISTS parts_no_going BEFORE UPDATE OF state ON finish_line
WHEN NEW.state = 'going' AND OLD.state != 'going' AND OLD.parts > 0 AND NEW.parts <= OLD.parts
BEGIN SELECT RAISE(ABORT, 'this task changes several projects, and this version of Workroom cannot finish them together'); END;
";

/// Make what is missing of it. After the steps of the database: one of them makes the table `projects` anew, and a
/// trigger goes with its table.
pub fn bring_up(conn: &Connection) -> Result<(), String> {
    for sql in [TABLE, PARTS] {
        conn.execute_batch(sql).map_err(super::err)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::*;
    use rusqlite::params;

    /// Task 1 of project 1 with a part, 2, in project 2; task 3 of project 2 is any task.
    fn file(dir: &testdir::TestDir) -> std::path::PathBuf {
        let path = dir.join("a.db");
        let c = open(&path).unwrap();
        for (id, project, part_of) in [(1, 1, 0), (2, 2, 1), (3, 2, 0)] {
            exec(
                &c,
                "INSERT INTO tasks (id, project_id, title, prompt, state, created_ts, part_of) \
                 VALUES (?1, ?2, 't', 'p', 'idle', 1, ?3)",
                params![id, project, part_of],
            )
            .unwrap();
        }
        path
    }

    fn finishes(c: &Connection, task: i64) -> Result<usize, String> {
        exec(
            c,
            "INSERT INTO finish_line (task_id, project_id, pos, since, run, state, seen, choices, checked, rounds, person_id) \
             VALUES (?1, 1, ?1, 1, 1, 'waits', 'c', '', 0, 0, '')",
            params![task],
        )
    }

    fn seen(c: &Connection) -> Vec<i64> {
        rows(c, "SELECT id FROM seen_tasks ORDER BY id", [])
            .unwrap()
            .iter()
            .filter_map(|r| r["id"].as_i64())
            .collect()
    }

    #[test]
    fn neither_a_task_with_parts_nor_a_part_is_finished_alone() {
        let dir = testdir::TestDir::new("wr", "parts-finish");
        let c = open(&file(&dir)).unwrap();
        for task in [1, 2] {
            let refused = finishes(&c, task).unwrap_err();
            assert!(refused.contains("several projects"), "{refused}");
        }
        finishes(&c, 3).expect("any other task is");
        // One in line when the person goes back to an earlier version does not go in either.
        let set = |sql: &str| c.execute_batch(sql);
        set("INSERT INTO finish_line (task_id, project_id, pos, since, run, state, seen, parts) VALUES (1, 1, 9, 1, 1, 'waits', 'c', 1)")
            .expect("by who takes its parts along it is");
        let goes = "UPDATE finish_line SET state = 'going' WHERE task_id = 1";
        assert!(set(goes)
            .unwrap_err()
            .to_string()
            .contains("several projects"));
        set("UPDATE finish_line SET state = 'going' WHERE task_id = 3").unwrap();
        set("UPDATE finish_line SET state = 'going', parts = parts + 1 WHERE task_id = 1").unwrap();
    }

    #[test]
    fn a_part_is_in_no_list_and_goes_with_its_task() {
        let dir = testdir::TestDir::new("wr", "parts-seen");
        let c = open(&file(&dir)).unwrap();
        assert_eq!(seen(&c), [1, 3]);
        c.execute_batch("DELETE FROM tasks WHERE id = 1").unwrap();
        let left = rows(&c, "SELECT id FROM tasks", []).unwrap();
        assert_eq!(left, [json!({"id": 3})]);
    }

    #[test]
    fn the_list_of_an_earlier_workroom_is_made_anew_once() {
        let dir = testdir::TestDir::new("wr", "parts-view");
        let path = file(&dir);
        let c = open(&path).unwrap();
        c.execute_batch(
            "DROP VIEW seen_tasks; CREATE VIEW seen_tasks AS SELECT * FROM tasks WHERE side_of = 0",
        )
        .unwrap();
        assert_eq!(seen(&c), [1, 2, 3]);
        drop(c);
        let c = open(&path).unwrap();
        assert_eq!(seen(&c), [1, 3]);
        let before = mark(&c).unwrap().0;
        drop(c);
        assert_eq!(mark(&open(&path).unwrap()).unwrap().0, before);
    }
}
