//! The folder a project works in: the one place that knows how the database keeps it. Everything else asks the project
//! ([`WorksIn`]) or the functions here, and names no column of it: `tests/checks/test_project_folder.py` refuses another
//! way. So the day a project has several folders, this file changes and its callers do not.
//!
//! The folder is a row of its own (`db/folders.rs`). A project's whole row, which holds what is about its main folder too,
//! is read from the view `project_rows`; what is about the folder is written with [`set`].

use rusqlite::{params, Connection, Params};
use serde_json::Value;

use crate::db;

/// What the whole row of a project is read from, for a query that joins it to another table. Nothing is written to it.
pub const ROWS: &str = "project_rows";

/// The statement that changes what is about a project's main folder: `columns` is what stands after SET, and the project's
/// number is the value at place `project`.
pub fn set(columns: &str, project: usize) -> String {
    format!("UPDATE folders SET {columns} WHERE id = (SELECT main_folder FROM projects WHERE id = ?{project})")
}

/// Where a project's work is: asked of its row, typed (`rows::Project`) or as JSON.
pub trait WorksIn {
    /// The folder on this machine. Settings, hooks and agents name a project by it.
    fn folder(&self) -> &str;
    /// The branch its tasks start from and end in.
    fn base_branch(&self) -> &str;
    /// The repository Workroom keeps for a plain folder (`engine/kept.rs`); empty for a git folder of the person's.
    fn history(&self) -> &str;

    /// A plain folder whose history Workroom keeps itself, not a git repository of the person's.
    fn is_kept(&self) -> bool {
        !self.history().is_empty()
    }
}

impl WorksIn for Value {
    fn folder(&self) -> &str {
        self["path"].as_str().unwrap_or("")
    }

    fn base_branch(&self) -> &str {
        self["base_branch"].as_str().unwrap_or("")
    }

    fn history(&self) -> &str {
        self["history"].as_str().unwrap_or("")
    }
}

/// Whole rows of projects: `rest` is what the query says after the table, such as `ORDER BY id`.
pub fn rows(c: &Connection, rest: &str, params: impl Params) -> Result<Vec<Value>, String> {
    db::rows(c, &format!("SELECT * FROM {ROWS} {rest}"), params)
}

/// Every project, in the order they were added.
pub fn all(c: &Connection) -> Result<Vec<Value>, String> {
    rows(c, "ORDER BY id", [])
}

/// The project that works in a folder, named as `add` was given it.
pub fn at(c: &Connection, folder: &str) -> Result<Option<Value>, String> {
    Ok(rows(c, "WHERE path = ?1", params![folder])?
        .into_iter()
        .next())
}

/// A project to add. Everything else about it starts at its default.
pub struct New<'a> {
    pub name: &'a str,
    pub folder: &'a str,
    pub base_branch: &'a str,
    pub history: &'a str,
    pub kind: &'a str,
}

/// Add a project; gives its id. A folder is one project's: a second one on it is refused.
pub fn add(c: &Connection, new: &New) -> Result<i64, String> {
    let both = || {
        let folder = db::insert(
            c,
            "INSERT INTO folders (name, path, base_branch, history) VALUES (?1, ?2, ?3, ?4)",
            params![
                db::folders::name_of(new.folder),
                new.folder,
                new.base_branch,
                new.history
            ],
        )?;
        db::insert(
            c,
            "INSERT INTO projects (name, main_folder, created_ts, kind) VALUES (?1, ?2, ?3, ?4)",
            params![new.name, folder, crate::clock::now(), new.kind],
        )
    };
    // Both rows or neither, inside a transaction of the caller's or without one.
    db::exec(c, "SAVEPOINT adding", [])?;
    let made = both();
    if made.is_err() {
        db::exec(c, "ROLLBACK TO adding", [])?;
    }
    db::exec(c, "RELEASE adding", [])?;
    made
}

/// A project of a test's own, on the branch `main`.
#[cfg(test)]
pub fn for_a_test(c: &Connection, name: &str, folder: &str) -> Result<i64, String> {
    let new = New {
        name,
        folder,
        base_branch: "main",
        history: "",
        kind: "",
    };
    add(c, &new)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rows::Project;

    fn fresh() -> Connection {
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(db::SCHEMA).unwrap();
        db::migrate(&conn).unwrap();
        conn
    }

    #[test]
    fn a_project_answers_the_same_from_its_typed_row_and_its_json_row() {
        let c = fresh();
        for (name, folder, history) in [
            ("site", "/w/site", ""),
            ("notes", "/w/notes", "/data/history/n.git"),
        ] {
            let new = New {
                name,
                folder,
                base_branch: "trunk",
                history,
                kind: "",
            };
            let id = add(&c, &new).unwrap();
            let json = at(&c, folder).unwrap().unwrap();
            let typed = db::typed_one(
                &c,
                &format!("SELECT * FROM {ROWS} WHERE id = ?1"),
                params![id],
                Project::from_row,
            )
            .unwrap()
            .unwrap();
            assert_eq!((typed.id, typed.name.as_str()), (id, name));
            for p in [&json as &dyn WorksIn, &typed] {
                assert_eq!(
                    (p.folder(), p.base_branch(), p.history(), p.is_kept()),
                    (folder, "trunk", history, !history.is_empty())
                );
            }
        }
        let folders: Vec<String> = all(&c).unwrap().iter().map(|p| p.folder().into()).collect();
        assert_eq!(folders, ["/w/site", "/w/notes"]);
    }

    #[test]
    fn a_folder_is_one_projects_and_an_unknown_one_nobodys() {
        let c = fresh();
        let new = New {
            name: "site",
            folder: "/w/site",
            base_branch: "main",
            history: "",
            kind: "",
        };
        add(&c, &new).unwrap();
        assert!(add(&c, &New { name: "b", ..new }).is_err());
        assert_eq!(at(&c, "/w/sit").unwrap(), None);
    }
}
