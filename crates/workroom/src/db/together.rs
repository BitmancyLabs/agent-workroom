//! Which other projects a project's tasks may change too (`engine/together.rs`): `project_links`, one row for each pair the
//! person chose. It goes one way: a task of `project_id` may be given a part in `also_id`, and none the other way round.
//!
//! A table of its own, with no column added to another: an earlier Workroom goes on beside it and knows no such task. No
//! step of the database's version is needed for that.

use rusqlite::Connection;

const TABLE: &str = "
CREATE TABLE IF NOT EXISTS project_links (project_id INTEGER NOT NULL, also_id INTEGER NOT NULL,
  person_id TEXT NOT NULL DEFAULT '', created_ts INTEGER NOT NULL,
  PRIMARY KEY (project_id, also_id), CHECK (project_id != also_id));
CREATE TRIGGER IF NOT EXISTS project_links_go_with_project AFTER DELETE ON projects BEGIN
  DELETE FROM project_links WHERE project_id = OLD.id OR also_id = OLD.id;
END;
";

/// Make what is missing of it. After the steps of the database: one of them makes the table `projects` anew, and a
/// trigger goes with its table.
pub fn bring_up(conn: &Connection) -> Result<(), String> {
    conn.execute_batch(TABLE).map_err(super::err)
}
