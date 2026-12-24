//! The commands of items' workflows in a copy of the database: one that is put back, and a daily backup, which a person
//! puts back by hand.

use rusqlite::Connection;

/// Stop them in the open database `schema`, a copy: one that waited to run, or ran and might run again after a start
/// (`engine/actions/command_wait.rs`). What it did since the copy was taken is not known there, so it is the person's to
/// run it. Nothing for a copy from before items had a workflow.
pub fn stop_in_copy(conn: &Connection, schema: &str) -> Result<(), String> {
    let columns = super::rows(conn, &format!("PRAGMA {schema}.table_info(tasks)"), [])?;
    if !columns.iter().any(|c| c["name"] == "flow") {
        return Ok(());
    }
    let sql = format!(
        "UPDATE {schema}.tasks SET flow = json_set(flow, '$.running', NULL, '$.waiting', 'flagged', '$.why', \
         'a copy of the database was put back, from while a command of the workflow waited or ran. It may have run since, \
         so it was not run again. Run this step again, move the item, choose an outcome or write to it to go on') \
         WHERE CASE WHEN json_valid(flow) THEN json_extract(flow, '$.running.action') END = 'run_command'"
    );
    conn.execute(&sql, [])
        .map(|_| ())
        .map_err(|e| e.to_string())
}
