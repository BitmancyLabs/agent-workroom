//! The database's copies: made before a new version of Workroom changes it, listed, and put back.
//!
//! A start goes through what this program needs of the database (`db::open_with`). When something has to change, all of
//! the database is copied first ([`copies`]), the copy is read through, and only then is the change made, whole or not at
//! all. So there is a way back from a change that went wrong and from a new version that turns out worse: `workroom
//! database put-back` ([`put_back`]). A database that a newer Workroom changed is not opened by an older one.
//!
//! The daily backups (`crate::backup`) are for the loss of the data and hold the record and the settings too. These copies
//! are the database alone, of the moment before a change. They hold conversations, as the database does: they are
//! in the data folder, which no sandbox is shown, in a folder of their own that only its owner can read, and no daily
//! backup takes them along.

use std::path::Path;
use std::time::{Duration, Instant};

use rusqlite::Connection;
use serde_json::json;

use crate::db::{self, Trouble};

pub mod cli;
pub mod copies;
mod put_back;
pub use put_back::GIVEN_FOR;

/// How often a database is copied again because another program wrote to it meanwhile, before that is told. A command
/// writes once or twice (`put-back` its step in the record, just after it let go of the database); another Workroom on the
/// same data folder never stops.
const TRIES: usize = 5;
/// The wait before it is copied again.
const BETWEEN: Duration = Duration::from_millis(200);

/// Open the database of the data folder `home` for all of Workroom's work, copied and changed first where this program
/// needs that. `begins` is called when it does and there is room for the copy, before each copy is made.
pub fn open_saying(home: &Path, mut begins: impl FnMut()) -> Result<Connection, Trouble> {
    let _held = copies::hold(home, false)?;
    for _ in 1..TRIES {
        match open_once(home, &mut begins) {
            Err(Trouble::Meanwhile) => std::thread::sleep(BETWEEN),
            opened => return opened,
        }
    }
    open_once(home, &mut begins)
}

fn open_once(home: &Path, begins: &mut impl FnMut()) -> Result<Connection, Trouble> {
    let file = crate::paths::db_file(home);
    let mut made = None;
    // Until the change is about to be made for good.
    let undone = std::cell::Cell::new(true);
    let opened = db::open_with(
        &file,
        |conn, version| {
            copies::room(home)?;
            begins();
            let began = Instant::now();
            // A flow check looks at what the page says meanwhile: the copy waits while this file is there.
            #[cfg(debug_assertions)]
            if let Some(file) = std::env::var_os("WORKROOM_TEST_COPY_WAITS_FILE") {
                while Path::new(&file).exists() {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
            }
            let copy = copies::make(conn, home, version, crate::clock::now())?;
            made = Some(copy.name.clone());
            copies::keep_few(home, &copy.name);
            Ok((copy, began))
        },
        |(copy, began)| {
            undone.set(false);
            println!(
                "Workroom keeps a copy of its database before it changes it: {}",
                copies::folder(home).join(&copy.name).display()
            );
            json!({"copy": copy.name, "folder": copies::folder(home), "bytes": copy.bytes,
                "milliseconds": began.elapsed().as_millis() as u64, "program": env!("CARGO_PKG_VERSION")})
        },
    );
    match (&opened, made) {
        // Only now: until the change is made, an older copy may be the better one.
        (Ok(_), Some(name)) => copies::keep_newest(home, &name),
        // Nothing was changed, so the database itself is what this copy holds. After an error of the very last step
        // that is not certain, and the copy stays.
        (Err(_), Some(name)) if undone.get() => copies::forget(home, &name),
        _ => {}
    }
    // The change needs room too, for the pages it writes anew.
    opened.map_err(|t| match t {
        Trouble::Other(why) if why.contains("disk is full") => {
            Trouble::NoRoom("the disk filled up while the database was changed".into())
        }
        t => t,
    })
}

/// [`open_saying`], its trouble in words.
pub fn open(home: &Path) -> Result<Connection, String> {
    open_saying(home, || {}).map_err(|t| words(&t))
}

/// What went wrong and what to do, for a person: on the page while Workroom cannot start, and where it was started.
pub fn words(trouble: &Trouble) -> String {
    match trouble {
        Trouble::Newer(version) => format!(
            "This Workroom is older than its data. A newer Workroom has changed the database (it is version {version}, this one knows {}), so this one does not open it. Nothing was changed. \
             Either start the newer Workroom again, or go back to the data from before that change: stop Workroom, run `workroom database copies` to see the copies, then `workroom database put-back NAME`, which first says what would be lost.",
            db::VERSION
        ),
        Trouble::NoRoom(why) => format!(
            "This version of Workroom has to change its database and keeps a copy of it first, but {why}. Nothing was changed. \
             Make room on the disk that holds Workroom's data folder. Workroom looks again every half minute and then goes on by itself."
        ),
        Trouble::Meanwhile => words(&Trouble::Other(
            "another program changed the database while it was copied, so it was left as it is: is another Workroom running on the same data folder?".into(),
        )),
        Trouble::Other(why) => format!(
            "Workroom could not open its database: {why}. A change of it is made whole or not at all, so none is left half made."
        ),
    }
}

/// What was done to the database and is not in the record yet, oldest first: who did it, the action, its detail.
pub fn log(conn: &Connection) -> Result<Vec<(i64, String, String, serde_json::Value)>, String> {
    let rows = db::rows(
        conn,
        "SELECT id, actor, action, detail FROM database_log ORDER BY id",
        [],
    )?;
    Ok(rows
        .iter()
        .map(|r| {
            let text = |k: &str| r[k].as_str().unwrap_or("").to_string();
            (
                r["id"].as_i64().unwrap_or(0),
                text("actor"),
                text("action"),
                serde_json::from_str(&text("detail")).unwrap_or_default(),
            )
        })
        .collect())
}

/// The record has this one now.
pub fn logged(conn: &Connection, id: i64) -> Result<(), String> {
    db::exec(conn, "DELETE FROM database_log WHERE id = ?1", [id]).map(|_| ())
}

#[cfg(test)]
mod said_index_tests;
#[cfg(test)]
mod tests;
