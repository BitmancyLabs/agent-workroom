//! A project's folder as a row of its own (`folders`), apart from the project (`projects`).
//!
//! - `folders` holds what is about a folder: where it is, its base branch, the history Workroom keeps for a plain one,
//!   and what is run on it (its check, its setup, the files a command makes, what follows a finish). [`COLUMNS`] names them.
//! - `project_folders` says which project uses which folder and whether its agents may `change` it or only `read` it.
//! - `projects.main_folder` is the folder a project works in. A column of the project and not a mark on the link: so
//!   there is always one, never two. Triggers hold it to a folder that is there and that the project may change.
//! - The view `project_rows` is a project with the columns of its main folder under the names they had while they were the
//!   project's own. Whole rows are read from it (`project_folder.rs`), so what reads a project's row, and the page's API,
//!   see what they saw before.
//!
//! For now every project has one folder, and a folder is one project's (`project_folders_folder`). No code deletes a
//! project or a folder.

use rusqlite::Connection;

use super::{err, exec, rows};

/// The columns that moved from the project to its folder, or came to the folder later.
pub const COLUMNS: &[&str] = &[
    "path",
    "base_branch",
    "history",
    "check_command",
    "check_carry",
    "check_prepare",
    "check_when",
    "check_fix",
    "check_needs",
    "check_ci",
    "check_ci_again",
    "check_ci_refused",
    "quick_check",
    "ready_build",
    "ready_said",
    "task_setup",
    "made_files",
    "made_command",
    "after_finish",
    "after_finish_waits",
    "after_group",
    "after_group_wait",
    "after_group_waits",
    "finish_by",
    "finish_merge",
    "finish_hold",
    "finish_key",
];

const RULES: &str = "
CREATE TABLE project_folders (project_id INTEGER NOT NULL, folder_id INTEGER NOT NULL,
  may TEXT NOT NULL CHECK (may IN ('change', 'read')), PRIMARY KEY (project_id, folder_id));
CREATE UNIQUE INDEX project_folders_folder ON project_folders (folder_id);
CREATE TRIGGER projects_main_folder_new AFTER INSERT ON projects BEGIN
  SELECT RAISE(ABORT, 'a project needs a main folder that is there')
    WHERE NOT EXISTS (SELECT 1 FROM folders WHERE id = NEW.main_folder);
  INSERT INTO project_folders (project_id, folder_id, may) VALUES (NEW.id, NEW.main_folder, 'change');
END;
CREATE TRIGGER projects_main_folder_other BEFORE UPDATE OF main_folder ON projects
  WHEN NOT EXISTS (SELECT 1 FROM project_folders WHERE project_id = NEW.id AND folder_id = NEW.main_folder AND may = 'change')
  BEGIN SELECT RAISE(ABORT, 'a main folder is one the project may change'); END;
CREATE TRIGGER project_folders_new BEFORE INSERT ON project_folders BEGIN
  SELECT RAISE(ABORT, 'a project uses only a folder that is there')
    WHERE NOT EXISTS (SELECT 1 FROM folders WHERE id = NEW.folder_id)
      OR NOT EXISTS (SELECT 1 FROM projects WHERE id = NEW.project_id);
  SELECT RAISE(ABORT, 'a main folder is one the project may change')
    WHERE NEW.may = 'read' AND EXISTS (SELECT 1 FROM projects WHERE id = NEW.project_id AND main_folder = NEW.folder_id);
END;
CREATE TRIGGER project_folders_main_stays BEFORE UPDATE ON project_folders
  WHEN EXISTS (SELECT 1 FROM projects WHERE id = OLD.project_id AND main_folder = OLD.folder_id)
    AND (NEW.project_id != OLD.project_id OR NEW.folder_id != OLD.folder_id OR NEW.may != 'change')
  BEGIN SELECT RAISE(ABORT, 'a main folder is one the project may change'); END;
CREATE TRIGGER project_folders_main_kept BEFORE DELETE ON project_folders
  WHEN EXISTS (SELECT 1 FROM projects WHERE id = OLD.project_id AND main_folder = OLD.folder_id)
  BEGIN SELECT RAISE(ABORT, 'a project keeps its main folder'); END;
CREATE TRIGGER folders_in_use BEFORE DELETE ON folders
  WHEN EXISTS (SELECT 1 FROM project_folders WHERE folder_id = OLD.id)
  BEGIN SELECT RAISE(ABORT, 'the folder is used by a project'); END;
";

/// A folder's own name: the last part of where it is.
pub fn name_of(path: &str) -> &str {
    path.trim_end_matches('/').rsplit('/').next().unwrap_or("")
}

fn is_there(c: &Connection, name: &str) -> Result<bool, String> {
    c.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE name = ?1)",
        [name],
        |r| r.get(0),
    )
    .map_err(err)
}

/// Is this column of `projects` one of the folder's in this database?
pub(super) fn moved(c: &Connection, column: &str) -> Result<bool, String> {
    Ok(COLUMNS.contains(&column) && is_there(c, "folders")?)
}

/// Give every project's folder its row, and take the folder's columns out of `projects`. Every project keeps its number
/// and every column that is not named here, one of an older Workroom's included; its folder gets the same number.
pub(super) fn apart(c: &Connection) -> Result<(), String> {
    if is_there(c, "folders")? {
        return Ok(());
    }
    let (own, stays): (Vec<_>, Vec<_>) = rows(c, "PRAGMA table_info(projects)", [])?
        .into_iter()
        .filter(|r| r["name"] != "id")
        .partition(|r| COLUMNS.contains(&r["name"].as_str().unwrap_or("")));
    let named = |of: &[serde_json::Value]| -> String {
        of.iter()
            .map(|r| format!(", \"{}\"", r["name"].as_str().unwrap_or("")))
            .collect()
    };
    let made = |of: &[serde_json::Value]| -> String {
        of.iter()
            .map(|r| {
                let word = |k: &str| r[k].as_str().unwrap_or("");
                let must = if r["notnull"] == 1 { " NOT NULL" } else { "" };
                let or = match r["dflt_value"].as_str() {
                    Some(value) => format!(" DEFAULT {value}"),
                    None => String::new(),
                };
                format!(", \"{}\" {}{must}{or}", word("name"), word("type"))
            })
            .collect()
    };
    // Numbers of projects are never given twice after a copy was put back (`database/put_back.rs`, `number_once`).
    let once: bool = c
        .query_row(
            "SELECT sql LIKE '%AUTOINCREMENT%' FROM sqlite_master WHERE type = 'table' AND name = 'projects'",
            [],
            |r| r.get(0),
        )
        .map_err(err)?;
    let given: i64 = match once {
        true => c
            .query_row(
                "SELECT COALESCE((SELECT seq FROM sqlite_sequence WHERE name = 'projects'), 0)",
                [],
                |r| r.get(0),
            )
            .map_err(err)?,
        false => 0,
    };
    let number = if once { " AUTOINCREMENT" } else { "" };
    // `(id INTEGER PRIMARY KEY` is how `number_once` finds a table whose rows are numbered.
    c.execute_batch(&format!(
        "CREATE TABLE folders (id INTEGER PRIMARY KEY, name TEXT NOT NULL{}, UNIQUE (path));
         INSERT INTO folders (id, name{own}) SELECT id, ''{own} FROM projects;
         CREATE TABLE projects_new (id INTEGER PRIMARY KEY{number}{}, main_folder INTEGER NOT NULL UNIQUE);
         INSERT INTO projects_new (id{stays}, main_folder) SELECT id{stays}, id FROM projects;
         DROP TABLE projects;
         ALTER TABLE projects_new RENAME TO projects;",
        made(&own),
        made(&stays),
        own = named(&own),
        stays = named(&stays),
    ))
    .map_err(err)?;
    if once {
        exec(c, "DELETE FROM sqlite_sequence WHERE name = 'projects'", [])?;
        exec(
            c,
            "INSERT INTO sqlite_sequence (name, seq) SELECT 'projects', max(?1, COALESCE(max(id), 0)) FROM projects",
            [given],
        )?;
    }
    for folder in rows(c, "SELECT id, path FROM folders", [])? {
        exec(
            c,
            "UPDATE folders SET name = ?1 WHERE id = ?2",
            rusqlite::params![
                name_of(folder["path"].as_str().unwrap_or("")),
                folder["id"].as_i64()
            ],
        )?;
    }
    c.execute_batch(RULES).map_err(err)?;
    exec(
        c,
        "INSERT INTO project_folders (project_id, folder_id, may) SELECT id, main_folder, 'change' FROM projects",
        [],
    )?;
    Ok(())
}

/// The view `project_rows` as this program needs it, made anew when it names other columns.
///
/// What is the folder's is taken from the folder alone, also where `projects` has a column of that name: a Workroom from
/// before the database had a version adds the ones it misses to `projects`, empty, before it finds that it cannot start.
pub(super) fn whole_rows(c: &Connection) -> Result<(), String> {
    if !is_there(c, "folders")? {
        return Ok(());
    }
    let own: String = rows(c, "PRAGMA table_info(projects)", [])?
        .iter()
        .filter_map(|r| r["name"].as_str())
        .filter(|name| !COLUMNS.contains(name))
        .map(|name| format!("p.\"{name}\", "))
        .collect();
    let wanted = format!(
        "CREATE VIEW project_rows AS SELECT {own}f.{} FROM projects p JOIN folders f ON f.id = p.main_folder",
        COLUMNS.join(", f.")
    );
    let have = super::one(
        c,
        "SELECT sql FROM sqlite_master WHERE type = 'view' AND name = 'project_rows'",
        [],
    )?;
    if have.is_some_and(|v| v["sql"] == wanted.as_str()) {
        return Ok(());
    }
    c.execute_batch(&format!("DROP VIEW IF EXISTS project_rows; {wanted};"))
        .map_err(err)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::project_folder;

    fn fresh() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(super::super::SCHEMA).unwrap();
        super::super::migrate(&conn).unwrap();
        conn
    }

    #[test]
    fn a_project_has_one_main_folder_that_is_there_and_that_it_may_change() {
        let c = fresh();
        let one = project_folder::for_a_test(&c, "one", "/one").unwrap();
        let two = project_folder::for_a_test(&c, "two", "/two").unwrap();
        exec(
            &c,
            "INSERT INTO folders (id, name, path, base_branch) VALUES (7, 'more', '/more', 'main')",
            [],
        )
        .unwrap();
        for (sql, why) in [
            (
                "INSERT INTO projects (name, created_ts) VALUES ('none', 1)",
                "NOT NULL",
            ),
            (
                "INSERT INTO projects (name, main_folder, created_ts) VALUES ('gone', 99, 1)",
                "that is there",
            ),
            (
                "INSERT INTO projects (name, main_folder, created_ts) VALUES ('same', 1, 1)",
                "UNIQUE",
            ),
            ("UPDATE projects SET main_folder = NULL WHERE id = 1", ""),
            (
                "UPDATE projects SET main_folder = 7 WHERE id = 1",
                "may change",
            ),
            ("UPDATE projects SET main_folder = 2 WHERE id = 1", ""),
            (
                "INSERT INTO project_folders (project_id, folder_id, may) VALUES (1, 2, 'read')",
                "UNIQUE",
            ),
            (
                "INSERT INTO project_folders (project_id, folder_id, may) VALUES (1, 7, 'all')",
                "CHECK",
            ),
            (
                "INSERT INTO project_folders (project_id, folder_id, may) VALUES (1, 99, 'change')",
                "that is there",
            ),
            (
                "INSERT INTO project_folders (project_id, folder_id, may) VALUES (99, 7, 'change')",
                "that is there",
            ),
            (
                "INSERT OR REPLACE INTO project_folders (project_id, folder_id, may) VALUES (1, 1, 'read')",
                "may change",
            ),
            (
                "UPDATE project_folders SET may = 'read' WHERE project_id = 1",
                "may change",
            ),
            (
                "UPDATE project_folders SET folder_id = 7 WHERE project_id = 1",
                "may change",
            ),
            (
                "DELETE FROM project_folders WHERE project_id = 1",
                "keeps its main folder",
            ),
            ("DELETE FROM folders WHERE id = 1", "used by a project"),
        ] {
            let said = exec(&c, sql, []).unwrap_err();
            assert!(said.contains(why), "{sql}: {said}");
        }
        assert_eq!((one, two), (1, 2));
        // Another folder of its own can become the main one.
        for sql in [
            "INSERT INTO project_folders (project_id, folder_id, may) VALUES (1, 7, 'change')",
            "UPDATE projects SET main_folder = 7 WHERE id = 1",
            "DELETE FROM project_folders WHERE project_id = 1 AND folder_id = 1",
            "DELETE FROM folders WHERE id = 1",
        ] {
            assert_eq!(exec(&c, sql, []), Ok(1), "{sql}");
        }
        let now = super::super::one(&c, "SELECT path FROM project_rows WHERE id = 1", []).unwrap();
        assert_eq!(now.unwrap()["path"], "/more");
    }

    #[test]
    fn a_folder_taken_already_leaves_nothing_of_the_new_project() {
        let c = fresh();
        project_folder::for_a_test(&c, "one", "/one").unwrap();
        assert!(project_folder::for_a_test(&c, "two", "/one").is_err());
        assert_eq!(rows(&c, "SELECT id FROM folders", []).unwrap().len(), 1);
        assert!(c.is_autocommit(), "no transaction is left open");
        // The folder is there, but its project's row cannot be written: neither stays.
        c.execute_batch("CREATE TRIGGER full BEFORE INSERT ON projects BEGIN SELECT RAISE(ABORT, 'the disk is full'); END;").unwrap();
        assert!(project_folder::for_a_test(&c, "two", "/two").is_err());
        assert_eq!(rows(&c, "SELECT id FROM folders", []).unwrap().len(), 1);
    }

    #[test]
    fn a_column_that_comes_later_is_added_where_it_belongs_and_read_with_the_project() {
        let c = fresh();
        project_folder::for_a_test(&c, "one", "/one").unwrap();
        c.execute_batch("DROP VIEW project_rows; ALTER TABLE folders DROP COLUMN quick_check; ALTER TABLE projects DROP COLUMN about;").unwrap();
        super::super::migrate(&c).unwrap();
        let row = super::super::one(&c, "SELECT quick_check, about FROM project_rows", []).unwrap();
        assert_eq!(
            row,
            Some(serde_json::json!({"quick_check": "", "about": ""}))
        );
        assert_eq!(
            rows(&c, "SELECT quick_check FROM folders", [])
                .unwrap()
                .len(),
            1
        );
        assert_eq!(rows(&c, "SELECT about FROM projects", []).unwrap().len(), 1);
    }

    #[test]
    fn a_folder_is_named_by_the_last_part_of_its_path() {
        for (path, name) in [("/a/b", "b"), ("/a/b c/", "b c"), ("/", ""), ("", "")] {
            assert_eq!(name_of(path), name, "{path}");
        }
    }

    #[test]
    fn an_older_workroom_that_added_its_empty_columns_to_projects_hides_nothing_of_the_folder() {
        let c = fresh();
        project_folder::for_a_test(&c, "one", "/one").unwrap();
        let set = project_folder::set("check_command = 'make test', history = '/kept'", 1);
        exec(&c, &set, [1]).unwrap();
        let before = rows(&c, "SELECT * FROM project_rows", []).unwrap();
        // As its `missing_columns` does. It does not get further: `path` it cannot add.
        for column in COLUMNS
            .iter()
            .filter(|c| !["path", "base_branch"].contains(c))
        {
            c.execute_batch(&format!(
                "ALTER TABLE projects ADD COLUMN {column} TEXT NOT NULL DEFAULT ''"
            ))
            .unwrap();
        }
        super::super::migrate(&c).unwrap();
        assert_eq!(rows(&c, "SELECT * FROM project_rows", []).unwrap(), before);
    }
}
