//! `workroom database copies` and `workroom database put-back NAME`.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use super::copies::{self, Copy};
use super::put_back::{self, Lost};
use crate::cmdline;

const USAGE: &str =
    "usage: workroom database copies [--home DIR] | put-back NAME [--yes] [--home DIR]";
/// How many tasks that would be lost are named.
const NAMED: usize = 12;

pub fn main(args: &[String]) -> ExitCode {
    let (mut plain, mut home, mut yes) = (Vec::new(), None, false);
    let mut words = cmdline::Words::new(args);
    while let Some(word) = words.next() {
        match word {
            "--home" => match words.value(word) {
                Ok(dir) => home = Some(dir),
                Err(_) => return cmdline::usage(USAGE),
            },
            "--yes" => yes = true,
            w if w.starts_with('-') => return cmdline::usage(USAGE),
            w => plain.push(w),
        }
    }
    let named = home.clone();
    let done = crate::home_folder(home).and_then(|home| match plain.as_slice() {
        ["copies"] if !yes => Ok(listed(&home)),
        ["put-back", name] => put(&home, name, yes, named.as_deref()),
        _ => Err(String::new()),
    });
    match done {
        Ok(text) => {
            print!("{text}");
            ExitCode::SUCCESS
        }
        Err(why) if why.is_empty() => cmdline::usage(USAGE),
        Err(why) => cmdline::failed("database", why),
    }
}

fn when(ts: i64) -> String {
    jiff::Timestamp::from_second(ts)
        .map(|t| {
            t.to_zoned_datetime(jiff::tz::TimeZone::system())
                .strftime("%A %-d %B %Y, %H:%M")
                .to_string()
        })
        .unwrap_or_default()
}

fn size(bytes: u64) -> String {
    match bytes >> 20 {
        0 => "under 1 MB".into(),
        mb => format!("{mb} MB"),
    }
}

fn listed(home: &Path) -> String {
    let all = copies::list(home);
    if all.is_empty() {
        return format!(
            "There is no copy yet: one is made when a new version of Workroom changes the database.\nThey are kept in {}\n",
            copies::folder(home).display()
        );
    }
    let mut out = format!(
        "Copies of the database in {}, newest first:\n",
        copies::folder(home).display()
    );
    for c in all {
        let what = if c.aside {
            "put aside when a copy was put back"
        } else {
            "made before a new version of Workroom changed it"
        };
        out.push_str(&format!(
            "  {}\n    {}, {}, {what}\n",
            c.name,
            when(c.ts),
            size(c.bytes)
        ));
    }
    out.push_str("To go back to one, stop Workroom and run `workroom database put-back NAME`. It says what would be lost and changes nothing yet.\n");
    out
}

/// What goes, in words.
fn lost_words(copy: &Copy, lost: Option<&Lost>) -> String {
    let Some(lost) = lost else {
        return "The database that is there now cannot be read, so what it has beyond the copy cannot be listed.\n".into();
    };
    let many = |n: i64, one: &str| {
        if n == 1 {
            format!("1 {one}")
        } else {
            format!("{n} {one}s")
        }
    };
    let mut out = format!(
        "Going back to {} loses what happened in Workroom since then:\n",
        when(copy.ts)
    );
    if *lost == Lost::default() {
        out.push_str("  no task, turn or project\n");
    }
    for name in &lost.projects {
        out.push_str(&format!(
            "  the project {name}, which has to be added again (its folder is not touched)\n"
        ));
    }
    if !lost.tasks.is_empty() {
        out.push_str(&format!("  {}:\n", many(lost.tasks.len() as i64, "task")));
        for (id, title) in lost.tasks.iter().take(NAMED) {
            out.push_str(&format!("    {id}  {}\n", crate::words::clip(title, 80)));
        }
        if lost.tasks.len() > NAMED {
            out.push_str(&format!("    and {} more\n", lost.tasks.len() - NAMED));
        }
    }
    if lost.turns > 0 {
        out.push_str(&format!(
            "  {} of agents, with their conversation\n",
            many(lost.turns, "turn")
        ));
    }
    if lost.moved > 0 {
        out.push_str(&format!(
            "  where {} got to since\n",
            many(lost.moved, "earlier task")
        ));
    }
    out
}

const STAYS: &str = "Files stay as they are: your project folders, what was merged, each task's working copy and branch, the record.\n\
Permissions you took back since stay taken back, and what agents used since still counts against your budgets. Settings of single projects and tasks go back with the rest.\n\
Every project is paused afterwards, so that no agent goes on with old work: look at each one, then resume it on its page.\n";

fn put(home: &Path, name: &str, yes: bool, named: Option<&str>) -> Result<String, String> {
    let all = copies::list(home);
    let copy = all.iter().find(|c| c.name == name).ok_or_else(|| {
        format!("there is no copy {name:?}: `workroom database copies` lists them")
    })?;
    let lost = put_back::lost(home, copy);
    let mut out = lost_words(copy, lost.as_ref());
    if !yes {
        let home_words = named.map(|h| format!(" --home {h}")).unwrap_or_default();
        out.push_str(STAYS);
        out.push_str(&format!(
            "The database as it is now is kept beside the copies, so this can be undone.\n\nNothing was changed yet. To do it, stop Workroom and run:\n  workroom database put-back {name} --yes{home_words}\n"
        ));
        return Ok(out);
    }
    let done = put_back::put_back(home, copy, crate::clock::now())?;
    out.push_str(&format!(
        "\nPut back: the database is the one of {} again.\n",
        when(copy.ts)
    ));
    if let Some(aside) = &done.aside {
        out.push_str(&format!(
            "The one until now is kept as {aside}. To undo this: `workroom database put-back {aside}`.\n"
        ));
    }
    for name in &done.removed {
        out.push_str(&format!("Removed to keep two: {name}\n"));
    }
    if let Some(why) = &done.unread {
        out.push_str(&format!(
            "The database until now could not be read ({why}), so not everything could be taken over from it.\n\
             What you allowed: every \"always allow\" and shared folder is gone, tasks ask before they edit, coordinators are off and the commands after Finish and for a ready-made build are taken out. Set again what you want.\n"
        ));
        out.push_str(match done.anchors {
            true => "What the record is checked against could be taken over: `workroom record verify` finds what it found before.\n",
            false => "What the record is checked against: the record's file was not touched, but `workroom record verify` will say of every entry since the copy was made that it is not confirmed, and if entries at its end are missing, nothing can tell any more.\n",
        });
    }
    if let Err(e) = to_record(home) {
        out.push_str(&format!(
            "The record has no entry of this yet ({e}); Workroom writes it when it starts.\n"
        ));
    }
    out.push_str(&format!(
        "Start the Workroom you want to go on with. A newer one than made this copy ({}) changes the database again when it starts, after a new copy.\n",
        program_of(copy)
    ));
    Ok(out)
}

fn program_of(copy: &Copy) -> String {
    format!("database version {}", copy.version)
}

/// Say what was done in the record now, as the next start would.
fn to_record(home: &Path) -> Result<(), String> {
    let file: PathBuf = crate::paths::db_file(home);
    let mut conn = rusqlite::Connection::open(file).map_err(|e| e.to_string())?;
    store::giving_way::wait_politely(&mut conn).map_err(|e| e.to_string())?;
    for (id, actor, action, detail) in super::log(&conn)? {
        crate::record_entry::append_as(home, &actor, &action, "database", detail)?;
        super::logged(&conn, id)?;
    }
    Ok(())
}
