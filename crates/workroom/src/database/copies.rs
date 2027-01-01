//! The folder of the database's copies: what is in it, a new one, and which stay.
//!
//! A copy is one file, `YYYYMMDD-HHMMSS-vN.db` (UTC, N the database's version), written under another name and renamed
//! once it was read through, so one that is there is whole. A database that was put aside when a copy was put back is
//! kept beside them as `…-vN-aside.db`, and can be put back in the same way.

use std::fs::{self, File};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use rusqlite::{Connection, OpenFlags};

use crate::backup;
use crate::db::{self, Trouble};
use crate::fsutil::private_dir;

/// The folder of the data folder they are in.
pub const FOLDER: &str = "database-copies";
/// How many copies stay, and how many databases put aside.
const KEPT: usize = 2;
const PARTIAL: &str = ".partial-";

pub fn folder(home: &Path) -> PathBuf {
    home.join(FOLDER)
}

#[derive(Clone, Debug, PartialEq)]
pub struct Copy {
    pub name: String,
    /// When it was made.
    pub ts: i64,
    /// The version of the database it holds.
    pub version: i64,
    /// It is a database that was put aside when a copy was put back.
    pub aside: bool,
    pub bytes: u64,
}

fn name_of(ts: i64, version: i64, aside: bool) -> String {
    let aside = if aside { "-aside" } else { "" };
    format!("{}-v{version}{aside}.db", backup::name_of(ts))
}

/// When it was made, its version, and whether it was put aside; none for a name that is not a copy's.
fn read_name(name: &str) -> Option<(i64, i64, bool)> {
    let stem = name.strip_suffix(".db")?;
    let (stem, aside) = match stem.strip_suffix("-aside") {
        Some(stem) => (stem, true),
        None => (stem, false),
    };
    let (time, version) = stem.split_once("-v")?;
    let digits = !version.is_empty() && version.bytes().all(|b| b.is_ascii_digit());
    Some((
        backup::time_of(time)?,
        version.parse().ok().filter(|_| digits)?,
        aside,
    ))
}

/// The copies there are, newest first.
pub fn list(home: &Path) -> Vec<Copy> {
    // A stop halfway through putting one aside leaves the database under two names: it is still the database.
    let live = fs::metadata(crate::paths::db_file(home)).map(|m| (m.dev(), m.ino()));
    let mut out: Vec<Copy> = fs::read_dir(folder(home))
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let (ts, version, aside) = read_name(&name)?;
            let meta = fs::symlink_metadata(e.path())
                .ok()
                .filter(|m| m.is_file())?;
            if live.as_ref().is_ok_and(|l| *l == (meta.dev(), meta.ino())) {
                return None;
            }
            Some(Copy {
                name,
                ts,
                version,
                aside,
                bytes: meta.len(),
            })
        })
        .collect();
    out.sort_by(|a, b| (b.ts, &b.name).cmp(&(a.ts, &a.name)));
    out
}

/// The copies as the settings show them.
pub fn view(home: &Path) -> serde_json::Value {
    let each: Vec<_> = list(home)
        .iter()
        .map(
            |c| serde_json::json!({"name": c.name, "ts": c.ts, "bytes": c.bytes, "aside": c.aside}),
        )
        .collect();
    serde_json::json!({"folder": folder(home), "copies": each})
}

/// A name no copy has yet: a second later than the last one of the same second.
pub(super) fn free_name(home: &Path, mut ts: i64, version: i64, aside: bool) -> (i64, String) {
    loop {
        let name = name_of(ts, version, aside);
        if fs::symlink_metadata(folder(home).join(&name)).is_err() {
            return (ts, name);
        }
        ts += 1;
    }
}

/// The folder, made for its owner only, without what a stop in the middle of a copy left in it.
pub(super) fn ready_folder(home: &Path) -> Result<PathBuf, String> {
    let dir = folder(home);
    private_dir(&dir)?;
    for e in fs::read_dir(&dir).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with(PARTIAL) {
            let _ = fs::remove_file(e.path());
        }
    }
    Ok(dir)
}

/// The free space of a folder's disk. A flow check can say how much there is, in a debug build only.
pub(super) fn free(dir: &Path) -> Option<u64> {
    #[cfg(debug_assertions)]
    if let Some(said) = std::env::var_os("WORKROOM_TEST_FREE_BYTES_FILE") {
        return fs::read_to_string(said).ok()?.trim().parse().ok();
    }
    crate::disk::free_bytes(dir)
}

/// What [`hold`] gives: held until it is dropped. It is let go by name, as closing the file is not enough: a program that is
/// being started at that moment has the file open too, until its own begins, and would hold it that much longer.
#[derive(Debug)]
pub(super) struct Held(pub(super) File);

impl Drop for Held {
    fn drop(&mut self) {
        let _ = rustix::fs::flock(&self.0, rustix::fs::FlockOperation::Unlock);
    }
}

/// Held by a start while it opens the database (`put_back` false: any number of them), and by a put-back until the
/// database is exchanged: a start that had the old file open and waited for it would go on with the one put aside. A
/// start waits for a put-back; a put-back finds a start at work and gives None.
pub(super) fn hold(home: &Path, put_back: bool) -> Result<Option<Held>, String> {
    use rustix::fs::{flock, FlockOperation};
    let dir = folder(home);
    private_dir(&dir)?;
    let at = dir.join("lock");
    let words = |e: std::io::Error| format!("{} could not be locked: {e}", at.display());
    let file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(&at)
        .map_err(words)?;
    let how = match put_back {
        true => FlockOperation::NonBlockingLockExclusive,
        false => FlockOperation::LockShared,
    };
    loop {
        match flock(&file, how) {
            Ok(()) => return Ok(Some(Held(file))),
            Err(rustix::io::Errno::INTR) => {}
            Err(rustix::io::Errno::WOULDBLOCK) => return Ok(None),
            Err(e) => return Err(words(e.into())),
        }
    }
}

/// Make a file for its owner only, empty, under a name that is no copy's yet.
pub(super) fn partial(dir: &Path, name: &str) -> Result<PathBuf, String> {
    let at = dir.join(format!("{PARTIAL}{name}"));
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&at)
        .map_err(|e| {
            format!(
                "a file for the copy could not be made in {}: {e}",
                dir.display()
            )
        })?;
    Ok(at)
}

/// Write a file, or a folder's names, through to the disk.
pub(super) fn sync(at: &Path) -> Result<(), String> {
    File::open(at)
        .and_then(|f| f.sync_all())
        .map_err(|e| format!("{} could not be written to the disk: {e}", at.display()))
}

/// Read a database's file through: whether it is whole, and the version it holds.
pub fn check(file: &Path) -> Result<i64, String> {
    let words = |e: rusqlite::Error| format!("it cannot be read: {e}");
    let conn = Connection::open_with_flags(
        file,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(words)?;
    let said = quick_check(&conn, "(1)");
    let whole = matches!(&said, Ok(said) if said == "ok");
    // SQLite does not say of which table a broken page is, or one that nothing uses any more.
    if !whole && !whole_but_for_the_index(&conn).unwrap_or(false) {
        return Err(match said {
            Ok(said) => format!("it is damaged: {said}"),
            Err(e) => words(e),
        });
    }
    db::version(&conn)
}

/// What SQLite finds wrong first in the database `(1)`, or in one table of it `('name')`.
pub(super) fn quick_check(conn: &Connection, of: &str) -> rusqlite::Result<String> {
    conn.query_row(&format!("PRAGMA quick_check{of}"), [], |r| r.get(0))
}

/// Is there an index of what was said (`crate::said_index`), and every table beside it whole? The index is no loss, it is
/// made anew from the rest.
fn whole_but_for_the_index(conn: &Connection) -> rusqlite::Result<bool> {
    let names: Vec<String> = conn
        .prepare("SELECT name FROM sqlite_master WHERE type = 'table'")?
        .query_map([], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let (index, others): (Vec<_>, Vec<_>) = names.iter().partition(|n| n.starts_with("said_"));
    for name in &others {
        if quick_check(conn, &format!("('{name}')"))? != "ok" {
            return Ok(false);
        }
    }
    Ok(!index.is_empty())
}

fn tables(conn: &Connection) -> Result<i64, String> {
    conn.query_row("SELECT count(*) FROM sqlite_master", [], |r| r.get(0))
        .map_err(|e| format!("database: {e}"))
}

/// Is there room for a copy of the database?
pub fn room(home: &Path) -> Result<(), Trouble> {
    backup::room_for_copy_in(&crate::paths::db_file(home), free(home)).map_err(Trouble::NoRoom)
}

/// Copy the open database, which holds `version`, and read the copy through.
pub fn make(conn: &Connection, home: &Path, version: i64, now: i64) -> Result<Copy, Trouble> {
    let dir = ready_folder(home)?;
    let (ts, name) = free_name(home, now, version, false);
    let at = partial(&dir, &name)?;
    let made = (|| {
        let copy = || conn.execute("VACUUM INTO ?1", [at.to_string_lossy()]);
        copy()
            .or_else(|e| match e.sqlite_error_code() {
                // Where only the index of what was said is damaged, the rest can be copied without it.
                Some(rusqlite::ErrorCode::DatabaseCorrupt)
                    if crate::said_index::leave_out(conn).is_ok() =>
                {
                    let _ = fs::remove_file(&at);
                    partial(&dir, &name).map_err(|_| e)?;
                    copy()
                }
                _ => Err(e),
            })
            .map_err(|e| match e.sqlite_error_code() {
                Some(rusqlite::ErrorCode::DiskFull) => {
                    Trouble::NoRoom("the disk filled up while the copy was made".into())
                }
                _ => Trouble::Other(format!("the copy of the database could not be made: {e}")),
            })?;
        let bad =
            |why: String| Trouble::Other(format!("the copy of the database is not good: {why}"));
        if check(&at).map_err(bad)? != version {
            return Err(bad("it has another version than the database".into()));
        }
        let copy = db::open_to_read(&at).map_err(|e| bad(format!("{e:?}")))?;
        if tables(&copy)? != tables(conn)? {
            return Err(bad("a table is missing in it".into()));
        }
        drop(copy);
        sync(&at)?;
        fs::rename(&at, dir.join(&name))
            .map_err(|e| format!("the copy could not be put in its place: {e}"))?;
        sync(&dir)?;
        let bytes = fs::metadata(dir.join(&name)).map_or(0, |m| m.len());
        Ok(Copy {
            name,
            ts,
            version,
            aside: false,
            bytes,
        })
    })();
    if made.is_err() {
        let _ = fs::remove_file(&at);
    }
    made
}

/// Which of the copies, newest first, stay. Two of those made before a change: the newest, and with it the way back to an
/// earlier Workroom, the newest of an older version (not of the highest one: who went back two versions and worked on has
/// their work in the lower); where there is none, the newest but one. And the two databases put aside last.
fn staying(all: &[Copy]) -> Vec<&Copy> {
    let made: Vec<&Copy> = all.iter().filter(|c| !c.aside).collect();
    let mut stay: Vec<&Copy> = made.first().copied().into_iter().collect();
    if let Some(newest) = made.first() {
        stay.extend(
            made.iter()
                .find(|c| c.version < newest.version)
                .or(made.get(1)),
        );
    }
    stay.extend(all.iter().filter(|c| c.aside).take(KEPT));
    stay
}

/// The copies that go now. The one `made` just now counts as the newest whatever the times in the others' names say: it is
/// the way back that the person is told of. A time later than now is from a clock that was ahead, and counts as the oldest.
pub(super) fn going(home: &Path, made: Option<&str>) -> Vec<String> {
    let mut all = list(home);
    let now = crate::clock::now();
    all.sort_by_key(|c| (Some(c.name.as_str()) != made, c.ts > now));
    let stay = staying(&all);
    all.iter()
        .filter(|c| !stay.contains(c))
        .map(|c| c.name.clone())
        .collect()
}

pub fn keep_newest(home: &Path, made: &str) {
    for name in going(home, Some(made)) {
        forget(home, &name);
    }
}

/// Starts that stop in the middle of the change, one after another, each leave a copy: they do not pile up either.
pub(super) fn keep_few(home: &Path, made: &str) {
    if list(home).iter().filter(|c| !c.aside).count() > KEPT + 1 {
        keep_newest(home, made);
    }
}

pub fn forget(home: &Path, name: &str) {
    let at = folder(home).join(name);
    // What a damaged database had beside it when it was put aside goes with it.
    for beside in ["", "-wal"] {
        let mut file = at.clone().into_os_string();
        file.push(beside);
        let _ = fs::remove_file(file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn copy(ts: i64, version: i64, aside: bool) -> Copy {
        Copy {
            name: name_of(ts, version, aside),
            ts,
            version,
            aside,
            bytes: 0,
        }
    }

    #[test]
    fn a_name_says_when_which_version_and_whether_it_was_put_aside() {
        for (ts, version, aside) in [(1_800_000_000, 0, false), (1_800_000_001, 12, true)] {
            assert_eq!(
                read_name(&name_of(ts, version, aside)),
                Some((ts, version, aside))
            );
        }
        for bad in [
            "workroom.db",
            "20261223-031500.db",
            "20261223-031500-v.db",
            "20261223-031500-v+1.db",
            ".partial-20261223-031500-v1.db",
            "20261223-031500-v1.db-wal",
        ] {
            assert_eq!(read_name(bad), None, "{bad}");
        }
    }

    /// Of copies made before one just now, each by its time from now and its version, those that go.
    fn gone(name: &str, older: &[(i64, i64)]) -> Vec<(i64, i64)> {
        let t = testdir::TestDir::new("wr-database", name);
        let (home, now) = (t.path(), crate::clock::now());
        fs::create_dir_all(folder(home)).unwrap();
        let names = older.iter().map(|(at, v)| name_of(now + at, *v, false));
        let all: Vec<String> = names.chain([name_of(now, 12, false)]).collect();
        for n in &all {
            fs::write(folder(home).join(n), "x").unwrap();
        }
        let goes = going(home, all.last().map(String::as_str));
        let of = |n: &String| older[all.iter().position(|a| a == n).unwrap()];
        goes.iter().map(of).collect()
    }

    #[test]
    fn a_copy_from_when_the_clock_was_ahead_does_not_drive_out_the_last_updates() {
        const DAY: i64 = 86_400;
        let (ahead, yesterday) = (365 * DAY, -DAY);
        let older = [(ahead, 10), (yesterday, 11)];
        assert_eq!(gone("ahead-older", &older), [(ahead, 10)]);
        // Of the same version, the time decides, and one that is yet to come is none.
        let same = [(ahead, 11), (yesterday, 11)];
        assert_eq!(gone("ahead-same", &same), [(ahead, 11)]);
        let none_older = [(ahead, 12), (yesterday, 12)];
        assert_eq!(gone("ahead-none", &none_older), [(ahead, 12)]);
    }

    /// The clock is right. The person went back two versions (from 12 to 10) half a year ago, worked on, and updated
    /// from 10 to 12 yesterday; now comes the next update. The 11 is of the time they went back from.
    #[test]
    fn after_going_back_two_versions_the_copy_of_yesterday_stays() {
        const DAY: i64 = 86_400;
        let older = [(-200 * DAY, 11), (-DAY, 10)];
        assert_eq!(gone("went-back", &older), [(-200 * DAY, 11)]);
    }

    #[test]
    fn two_stay_and_the_way_back_to_an_older_version_is_one_of_them() {
        let names = |all: &[Copy]| staying(all).iter().map(|c| c.ts).collect::<Vec<_>>();
        assert_eq!(names(&[]), Vec::<i64>::new());
        assert_eq!(names(&[copy(9, 1, false)]), [9]);
        assert_eq!(
            names(&[copy(9, 1, false), copy(8, 1, false), copy(7, 1, false)]),
            [9, 8]
        );
        assert_eq!(
            names(&[
                copy(9, 2, false),
                copy(8, 2, false),
                copy(7, 1, false),
                copy(6, 0, false)
            ]),
            [9, 7]
        );
        assert_eq!(
            names(&[
                copy(9, 2, true),
                copy(8, 2, false),
                copy(7, 1, true),
                copy(6, 0, true)
            ]),
            [8, 9, 7]
        );
    }
}
