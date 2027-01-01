//! Daily backups of what Workroom could not make again: its database, the record and the settings folder (the
//! settings file, organizations, workflows, named agents and prompts). Not the projects, which are the person's own
//! repositories and hold every task's branch, nor what a task works in (worktrees, sandbox copies, check copies),
//! which Workroom makes again. Nor the keys (`keys/`, and the hooks' in `hooks/`): each is promised to be in one file
//! and no other place (`keys.rs`, `hooks.rs`), so after going back to a backup they are set again. Nor what is secret
//! in the settings folder (`secrets.rs`): the local authority's folder `https/`, the page's password and sign-ins, a
//! certificate's key of the person's own, sign-in files. The backup's `README.txt` says what to do without them, and
//! `never_in_a_backup` of the record's entry names those that were there: nothing went wrong with these.
//!
//! A backup is a folder `backups/YYYYMMDD-HHMMSS` (UTC) in the data folder, readable by its owner only. The record is
//! copied while the record's lock keeps every append out, and where its anchor copy stood is read then; the database
//! is copied after, without the lock, with SQLite's `VACUUM INTO` (a consistent copy of a database in use), and the
//! anchor rows of entries appended meanwhile are taken out of the copy. So the two agree: the backup folder is a data
//! folder of its own, and `workroom record verify --home` that folder checks it. It is written as `.partial-NAME` and renamed when whole, so
//! a backup that is there is whole. The newest `backup.keep` are kept (7 by default; 0 makes none). What is left out
//! (a link, a file too large, a settings entry that cannot be read) is said in what `make` gives, for the record.
//!
//! What it does not do: keep a copy anywhere else. A backup on the same disk guards against a mistake, a bad upgrade
//! or a damaged file, not against losing the disk; copy the backups folder elsewhere for that, or make it a link to
//! another disk.

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

use crate::fsutil::private_dir;

mod secrets;
use secrets::Secrets;

/// The folder of the data folder the backups are in.
pub const FOLDER: &str = "backups";
/// How often one is made.
pub const EVERY_SECS: i64 = 24 * 3600;
/// After a backup that failed, how long before the next try.
pub const AGAIN_SECS: i64 = 3600;
/// A file of the settings folder larger than this is left out: that folder holds words, and something this large
/// was put there for another reason.
const MOST_FILE: u64 = 16 << 20;
const NAME: &str = "%Y%m%d-%H%M%S";

/// A backup made.
pub struct Made {
    pub name: String,
    pub bytes: u64,
    /// The older backups removed to keep `keep`.
    pub removed: Vec<String>,
    /// What was left out of it, and why (a link, a file too large, an entry of the settings folder that could not be
    /// copied).
    pub left_out: Vec<String>,
    /// The secrets of the settings folder that are there and, as always, not in the backup (`secrets.rs`).
    pub never: Vec<String>,
}

/// The name of a backup made at `ts`.
pub fn name_of(ts: i64) -> String {
    jiff::Timestamp::from_second(ts)
        .map(|t| t.strftime(NAME).to_string())
        .unwrap_or_default()
}

/// When a backup of this name was made; none for a name that is not one.
pub fn time_of(name: &str) -> Option<i64> {
    if name.len() != 15 {
        return None;
    }
    jiff::civil::DateTime::strptime(NAME, name)
        .ok()?
        .to_zoned_datetime(jiff::tz::TimeZone::UTC)
        .ok()
        .map(|z| z.timestamp().as_second())
}

/// The backups there are, oldest first.
pub fn list(home: &Path) -> Vec<(i64, String)> {
    let mut out: Vec<(i64, String)> = fs::read_dir(home.join(FOLDER))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            time_of(&name).map(|t| (t, name))
        })
        .collect();
    out.sort();
    out
}

/// When the newest backup made at `now` or before was made. One dated later was made while the clock was wrong (ahead
/// then, or behind now): counted, it would stop backups until that time and show as recent with an age below zero.
pub fn newest_by(home: &Path, now: i64) -> Option<i64> {
    list(home)
        .into_iter()
        .map(|(t, _)| t)
        .filter(|t| *t <= now)
        .max()
}

/// How a folder is copied into a backup: its folders and plain files, readable by their owner only; no link is
/// followed or copied, nothing under any of `skip` is copied, and a file larger than `most` is left out. What is left
/// out is said in `left_out`, by its path from `base` after `label`. With `go_on`, an entry that cannot be read or
/// copied is left out and said too (the settings folder: one bad entry does not cost the whole backup); without it,
/// it fails the copy (the record). What `secrets` knows is not copied and is named in `never`.
struct Copier {
    label: &'static str,
    base: PathBuf,
    skip: Vec<PathBuf>,
    secrets: Option<Secrets>,
    most: u64,
    go_on: bool,
    left_out: Vec<String>,
    never: Vec<String>,
}

/// At most this many entries left out are named, so that one folder of many does not make the entry large.
const MOST_NAMED: usize = 20;

/// Add to a list of what was left out, up to [`MOST_NAMED`].
fn add_named(list: &mut Vec<String>, named: &str) {
    match list.len() {
        n if n < MOST_NAMED => list.push(crate::words::clip(named, 300)),
        MOST_NAMED => list.push("and more".into()),
        _ => {}
    }
}

impl Copier {
    fn new(label: &'static str, base: &Path, skip: Vec<PathBuf>, most: u64, go_on: bool) -> Copier {
        Copier {
            label,
            base: base.to_path_buf(),
            skip,
            secrets: None,
            most,
            go_on,
            left_out: Vec::new(),
            never: Vec::new(),
        }
    }

    /// The path as it is named in what was left out: from `base`, after `label`.
    fn named(&self, path: &Path) -> String {
        let rel = path.strip_prefix(&self.base).unwrap_or(path);
        format!("{}/{}", self.label, rel.display())
    }

    fn leave_out(&mut self, path: &Path, why: &str) {
        let named = format!("{}: {why}", self.named(path));
        add_named(&mut self.left_out, &named);
    }

    /// An error of one entry: left out and said with `go_on`, else the copy's error.
    fn failed(&mut self, path: &Path, e: String) -> Result<u64, String> {
        if self.go_on {
            self.leave_out(path, &e);
            Ok(0)
        } else {
            Err(e)
        }
    }

    /// Copy the folder `from` to `to`. Gives the bytes copied.
    fn tree(&mut self, from: &Path, to: &Path) -> Result<u64, String> {
        if let Err(e) = private_dir(to) {
            return self.failed(from, e);
        }
        let entries = match fs::read_dir(from) {
            Ok(entries) => entries,
            Err(e) => return self.failed(from, format!("could not be read: {e}")),
        };
        let mut bytes = 0;
        for e in entries {
            let e = match e {
                Ok(e) => e,
                Err(e) => {
                    bytes += self.failed(from, format!("could not be read: {e}"))?;
                    continue;
                }
            };
            let path = e.path();
            if self.skip.iter().any(|s| path.starts_with(s)) {
                continue;
            }
            bytes += self.entry(&path, &to.join(e.file_name()))?;
        }
        Ok(bytes)
    }

    /// Copy one folder or plain file to `target`; a secret is not copied, and anything else, or a file larger than
    /// `most`, is left out and said.
    fn entry(&mut self, path: &Path, target: &Path) -> Result<u64, String> {
        let meta = match fs::symlink_metadata(path) {
            Ok(meta) => meta,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(0),
            Err(e) => return self.failed(path, format!("could not be read: {e}")),
        };
        let secret = self.secrets.as_ref().is_some_and(|s| {
            s.is_at(path, meta.is_dir())
                || meta.is_file() && meta.len() <= self.most && s.is_in(path)
        });
        if secret {
            let named = self.named(path);
            add_named(&mut self.never, &named);
            return Ok(0);
        }
        if meta.is_dir() {
            return self.tree(path, target);
        }
        if meta.is_symlink() {
            self.leave_out(path, "a link, which is not followed");
            return Ok(0);
        }
        if !meta.is_file() {
            self.leave_out(path, "not a file or a folder");
            return Ok(0);
        }
        if meta.len() > self.most {
            self.leave_out(path, &format!("larger than {} MiB", self.most >> 20));
            return Ok(0);
        }
        let copied = fs::copy(path, target)
            .map_err(|e| format!("could not be copied: {e}"))
            .and_then(|_| {
                fs::set_permissions(target, fs::Permissions::from_mode(0o600))
                    .map_err(|e| format!("could not be made private: {e}"))
            });
        match copied {
            Ok(()) => Ok(meta.len()),
            // Gone since it was looked at, as one that went before it was: the record's file of waiting steps goes when
            // the last of them is in the record.
            Err(_) if fs::symlink_metadata(path).is_err() => Ok(0),
            Err(e) => self.failed(path, e),
        }
    }
}

/// Refuse to copy the database `db` into `dir` when the disk has not room for it: a copy that fills the disk stops
/// Workroom's own writes (the database's and the record's) as well as the backup's.
fn room_for_copy(db: &Path, dir: &Path) -> Result<(), String> {
    room_for_copy_in(db, crate::disk::free_bytes(dir))
}

/// The same, with the free space already known.
pub(crate) fn room_for_copy_in(db: &Path, free: Option<u64>) -> Result<(), String> {
    let size = |p: PathBuf| fs::metadata(p).map(|m| m.len()).unwrap_or(0);
    let mut wal = db.as_os_str().to_os_string();
    wal.push("-wal");
    let needed = size(db.to_path_buf()) + size(PathBuf::from(wal));
    room_for(needed, free)
}

/// Whether `needed` bytes and a margin (a tenth, and 64 MiB at least) fit in `free`; an unknown free space does not
/// stop the copy.
pub(crate) fn room_for(needed: u64, free: Option<u64>) -> Result<(), String> {
    let want = needed.saturating_add((needed / 10).max(64 << 20));
    match free {
        Some(free) if free < want => Err(format!(
            "there is not room on the disk for a copy of the database: {} MiB needed, {} MiB free",
            want >> 20,
            free >> 20
        )),
        _ => Ok(()),
    }
}

/// The anchor copy's last entry number, and the entry being written (number, hash, line) if any.
type Anchored = (i64, Option<(i64, String, String)>);

/// Where the anchor copy stands now; none when the database has no anchor copy.
fn anchored_now(conn: &rusqlite::Connection) -> Result<Option<Anchored>, String> {
    use rusqlite::OptionalExtension;
    let err = |e: rusqlite::Error| format!("the database could not be read: {e}");
    let has: i64 = conn
        .query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name IN ('ledger_index', 'ledger_intent')",
            [],
            |r| r.get(0),
        )
        .map_err(err)?;
    if has < 2 {
        return Ok(None);
    }
    let upto: i64 = conn
        .query_row("SELECT COALESCE(MAX(seq), 0) FROM ledger_index", [], |r| {
            r.get(0)
        })
        .map_err(err)?;
    let intent = conn
        .query_row(
            "SELECT seq, hash, line FROM ledger_intent WHERE one = 1",
            [],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()
        .map_err(err)?;
    Ok(Some((upto, intent)))
}

/// What the settings folder holds beside its settings file: what is the default organization's, and the folder of the
/// others. When the settings folder is the data folder itself, or the settings file cannot be read (so what it points to
/// is not known), only these and the settings file are copied.
fn beside_the_file() -> impl Iterator<Item = &'static str> {
    crate::orgs::PARTS.into_iter().chain(["orgs"])
}

/// Copy the settings folder of the settings file `file` into `to`, without the data folder `home` (a real path). Both
/// are compared by their real paths, so a settings folder named another way (a relative `WORKROOM_CONFIG`, a link,
/// `..`) is still known as holding the data folder or being in it. An entry that cannot be copied is left out and
/// said in `left_out`, with what else was left out; the secrets there (`secrets.rs`) are named in `never`.
fn copy_settings(
    file: &Path,
    home: &Path,
    to: &Path,
    left_out: &mut Vec<String>,
    never: &mut Vec<String>,
) -> Result<u64, String> {
    let dir = match file.parent() {
        Some(d) if !d.as_os_str().is_empty() => d,
        _ => Path::new("."),
    };
    let Ok(dir) = fs::canonicalize(dir) else {
        return Ok(0);
    };
    if !dir.is_dir() {
        return Ok(0);
    }
    let Some(name) = file.file_name() else {
        return Ok(0);
    };
    let real_file = dir.join(name);
    let settings = crate::settings::Settings::load_from(Some(real_file.clone())).ok();
    // A folder in the data folder holds none of the data folder's own, unless it is one of them; one that holds the
    // data folder leaves it out.
    let skip = if dir == home {
        Vec::new()
    } else if dir.starts_with(home) {
        vec![home.join(FOLDER), home.join("keys"), home.join("hooks")]
    } else {
        vec![home.to_path_buf()]
    };
    let mut c = Copier::new("settings", &dir, skip, MOST_FILE, true);
    c.secrets = Some(Secrets::of(
        &real_file,
        settings.as_ref(),
        crate::paths::user_home().as_deref(),
    ));
    let bytes = if dir == home || settings.is_none() {
        private_dir(to)?;
        let mut bytes = 0;
        // The secrets beside the file are gone through as well, so that they are named as they are elsewhere.
        let entries = std::iter::once(real_file.clone())
            .chain(beside_the_file().map(|n| dir.join(n)))
            .chain(secrets::beside(&real_file));
        for path in entries {
            if let Some(name) = path.file_name() {
                bytes += c.entry(&path, &to.join(name))?;
            }
        }
        if settings.is_none() {
            // Not the error's own words: they can quote the file.
            add_named(
                &mut c.left_out,
                "settings: the settings file could not be read, so only it and the organizations, named agents, \
                 workflows, prompts, goals and workspaces beside it were copied",
            );
        }
        bytes
    } else {
        c.tree(&dir, to)?
    };
    left_out.append(&mut c.left_out);
    c.never.sort();
    never.append(&mut c.never);
    Ok(bytes)
}

const README: &str = "A backup of Workroom's own data, made by Workroom.\n\n\
This folder is a data folder of its own: `workroom record verify --home THIS-FOLDER` checks its record against its\n\
database. To go back to it, stop Workroom, move the data folder's workroom.db (and any workroom.db-wal and\n\
workroom.db-shm beside it) and record aside, copy those of this folder in their place, copy settings/ over the\n\
settings folder (~/.config/workroom), and start Workroom again.\n\n\
Keys, passwords and sign-ins are left out of every backup on purpose, so that a copy of it gives nobody access.\n\
Copying settings/ over the settings folder does not remove those still there: they go on working. If they were\n\
lost too:\n\n\
- The page's password (page-password), whose it is (page-account), who was signed in (page-sessions) and its backup\n\
\x20 code (page-backup-code): choose a password again with `workroom password set`, then sign in again in each browser\n\
\x20 and make a new backup code if you want one. It is the password of the person who runs the computer.\n\
- Workroom's own https certificates (the https folder): nothing to do on this machine. Workroom makes new ones by\n\
\x20 itself at the next start that serves https. Each phone or computer that trusted the old one must trust the new\n\
\x20 one: open /https on it and follow the steps there.\n\
- A certificate of your own (the settings https.cert and https.key): put its key, and the certificate if it is\n\
\x20 missing, back where these settings say before you start Workroom: when it is to serve https, it does not start\n\
\x20 without them. Or take both settings out (`workroom config unset https.cert`, and the same for https.key), and\n\
\x20 Workroom makes its own.\n\
- The accounts' keys, the tools' keys and the webhooks' keys: set them again.\n\
- An agent program's sign-in kept in the settings folder: sign in with that program again.\n\
- Any other file in the settings folder that is a private key or a sign-in by its name (such as .pem, .key or .env)\n\
\x20 or by what it holds: put it back from where you keep it.\n\n\
The record's workroom.backup entry for this backup names the ones that were in the settings folder.\n";

/// Make a backup of the data folder `home`, with the folder of the settings file `settings` when there is one, and
/// keep the newest `keep`.
pub fn make(home: &Path, settings: Option<&Path>, keep: usize, now: i64) -> Result<Made, String> {
    make_with(home, settings, keep, now, &mut || {})
}

/// `make`, calling `between` once the record is copied (for a test of what is held meanwhile).
fn make_with(
    home: &Path,
    settings: Option<&Path>,
    keep: usize,
    now: i64,
    between: &mut dyn FnMut(),
) -> Result<Made, String> {
    let home = &fs::canonicalize(home).unwrap_or_else(|_| home.to_path_buf());
    let root = home.join(FOLDER);
    private_dir(&root)?;
    let name = name_of(now);
    if name.is_empty() {
        return Err(format!("no name for a backup at {now}"));
    }
    // A backup is made one at a time: any half-made one is left from a stop in the middle of one, whatever its name.
    for e in fs::read_dir(&root).into_iter().flatten().flatten() {
        if e.file_name().to_string_lossy().starts_with(".partial-") {
            let _ = fs::remove_dir_all(e.path());
        }
    }
    let partial = root.join(format!(".partial-{name}"));
    private_dir(&partial)?;
    let (mut left_out, mut never) = (Vec::new(), Vec::new());
    let made = (|| -> Result<u64, String> {
        let record = home.join("record");
        let db = crate::paths::db_file(home);
        let into = crate::paths::db_file(&partial);
        let conn = rusqlite::Connection::open_with_flags(
            &db,
            rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(|e| format!("the database could not be opened: {e}"))?;
        conn.busy_timeout(std::time::Duration::from_secs(30))
            .map_err(|e| e.to_string())?;
        // Under the record's lock, so that no append is half done: the record's bytes, and where its anchor copy
        // stands (its last entry and the entry being written, if a stop left one). The lock is held for a file copy
        // and two reads that never wait for a writer (WAL), not for the database's copy, so appends are not held up.
        let (mut bytes, anchored) = {
            let _held = ledger::record::read_lock(&crate::paths::record_file(home));
            let anchored = anchored_now(&conn)?;
            let mut bytes = 0;
            if record.is_dir() {
                // The steps that wait to go into it are taken along, but not a new file of them that is being written.
                let half = ledger::waiting::new_file_of(&crate::paths::record_file(home));
                let mut c =
                    Copier::new("record", &record, vec![root.clone(), half], u64::MAX, false);
                bytes += c.tree(&record, &partial.join("record"))?;
                left_out.append(&mut c.left_out);
            }
            (bytes, anchored)
        };
        between();
        room_for_copy(&db, &root)?;
        conn.execute("VACUUM INTO ?1", [into.to_string_lossy()])
            .map_err(|e| format!("the database could not be copied: {e}"))?;
        drop(conn);
        // Put back by hand, it may be of long ago: what a command did since is not known then.
        rusqlite::Connection::open(&into)
            .map_err(|e| e.to_string())
            .and_then(|c| crate::db::commands::stop_in_copy(&c, "main"))
            .map_err(|e| {
                format!("the commands that wait or run could not be stopped in the database's copy: {e}")
            })?;
        // The copy is of a later moment than the record's. Its anchor rows up to the record's last are the same as
        // they were then: rows are only ever added, each for the next number, never changed or taken away. Rows past
        // it are of entries appended since, which the copied record does not hold, so they go; and the entry being
        // written is put back as it was.
        if let Some((upto, intent)) = anchored {
            let c = rusqlite::Connection::open(&into)
                .map_err(|e| format!("the database's copy could not be opened: {e}"))?;
            c.execute("DELETE FROM ledger_index WHERE seq > ?1", [upto])
                .and_then(|_| c.execute("DELETE FROM ledger_intent", []))
                .and_then(|_| match &intent {
                    Some((seq, hash, line)) => c.execute(
                        "INSERT INTO ledger_intent (one, seq, hash, line) VALUES (1, ?1, ?2, ?3)",
                        (seq, hash, line),
                    ),
                    None => Ok(0),
                })
                .map_err(|e| {
                    format!("the database's copy could not be made to match the record: {e}")
                })?;
        }
        fs::set_permissions(&into, fs::Permissions::from_mode(0o600)).map_err(|e| e.to_string())?;
        bytes += fs::metadata(&into).map(|m| m.len()).unwrap_or(0);
        if let Some(s) = settings {
            let to = partial.join("settings");
            bytes += copy_settings(s, home, &to, &mut left_out, &mut never)?;
        }
        fs::write(partial.join("README.txt"), README).map_err(|e| e.to_string())?;
        Ok(bytes)
    })();
    let bytes = match made {
        Ok(b) => b,
        Err(e) => {
            let _ = fs::remove_dir_all(&partial);
            return Err(e);
        }
    };
    let done = root.join(&name);
    let _ = fs::remove_dir_all(&done);
    fs::rename(&partial, &done)
        .map_err(|e| format!("the backup could not be put in place: {e}"))?;
    // The one just made is kept whatever its name says: with the clock behind, it is named before older ones.
    let mut removed = Vec::new();
    let others: Vec<_> = list(home).into_iter().filter(|(_, n)| *n != name).collect();
    for (_, old) in others
        .iter()
        .take(others.len().saturating_sub(keep.max(1) - 1))
    {
        if fs::remove_dir_all(root.join(old)).is_ok() {
            removed.push(old.clone());
        }
    }
    Ok(Made {
        name,
        bytes,
        removed,
        left_out,
        never,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A data folder with a database, a record, keys, a webhook's key and an earlier backup, under `base/home`.
    fn data_folder(base: &Path) -> std::path::PathBuf {
        let home = base.join("home");
        fs::create_dir_all(home.join("record")).unwrap();
        fs::write(home.join("record/ledger.ndjson"), "").unwrap();
        rusqlite::Connection::open(crate::paths::db_file(&home))
            .unwrap()
            .execute_batch("CREATE TABLE t (x INTEGER)")
            .unwrap();
        for (f, text) in [
            ("keys/a.key", "secret"),
            ("hooks/h.secret", "secret"),
            ("answers.key", "secret"),
            ("backups/20200101-000000/workroom.db", "old"),
        ] {
            fs::create_dir_all(home.join(f).parent().unwrap()).unwrap();
            fs::write(home.join(f), text).unwrap();
        }
        fs::canonicalize(home).unwrap()
    }

    fn files_in(dir: &Path) -> Vec<String> {
        let mut out = Vec::new();
        let mut todo = vec![dir.to_path_buf()];
        while let Some(d) = todo.pop() {
            for e in fs::read_dir(&d).into_iter().flatten().flatten() {
                if e.file_type().unwrap().is_dir() {
                    todo.push(e.path());
                } else {
                    let rel = e
                        .path()
                        .strip_prefix(dir)
                        .unwrap()
                        .to_string_lossy()
                        .into_owned();
                    out.push(rel);
                }
            }
        }
        out.sort();
        out
    }

    /// A person puts a backup back by copying its files: a command that waited or ran as it was made does not run a
    /// second time then.
    #[test]
    fn a_backup_holds_no_command_of_a_workflow_that_goes_on_by_itself() {
        let t = testdir::TestDir::new("wr-backup", "commands");
        let home = data_folder(t.path());
        let flows = |home: &Path| -> Vec<serde_json::Value> {
            let c = rusqlite::Connection::open(crate::paths::db_file(home)).unwrap();
            let mut all = c.prepare("SELECT flow FROM tasks ORDER BY id").unwrap();
            let rows = all.query_map([], |r| r.get::<_, String>(0)).unwrap();
            rows.map(|f| serde_json::from_str(&f.unwrap()).unwrap())
                .collect()
        };
        rusqlite::Connection::open(crate::paths::db_file(&home))
            .unwrap()
            .execute_batch(
                r#"CREATE TABLE tasks (id INTEGER PRIMARY KEY, flow TEXT);
                   INSERT INTO tasks (flow) VALUES ('{"moves":2,"running":{"action":"run_command","waits":true,"n":1}}'),
                     ('{"running":{"action":"run_command","again":true}}'), ('{"running":{"action":"run_check"}}');"#,
            )
            .unwrap();
        let before = flows(&home);
        let made = make(&home, None, 7, crate::cron::utc(2026, 12, 25, 9, 5)).unwrap();
        let kept = flows(&home.join(FOLDER).join(&made.name));
        for flow in &kept[..2] {
            assert!(
                flow["running"].is_null() && flow["waiting"] == "flagged",
                "{flow}"
            );
            assert!(flow["why"].as_str().unwrap().contains("may have run since"));
        }
        assert_eq!(kept[0]["moves"], 2);
        assert_eq!(kept[2], before[2], "a check that waited goes on");
        assert_eq!(flows(&home), before, "the database in use is as it was");
    }

    #[test]
    fn appends_go_on_while_the_database_is_copied_and_the_backup_still_agrees() {
        let t = testdir::TestDir::new("wr-backup", "lock-order");
        let home = data_folder(t.path());
        let file = crate::paths::record_file(&home);
        let mut s = store::Store::open(&crate::paths::db_file(&home)).unwrap();
        let r = ledger::Record::new(&file);
        let entry = |action| ledger::NewEntry {
            org: "local",
            actor: "test",
            action,
            subject: "s",
            detail: ledger::json::Map::new(),
        };
        for a in ["one", "two"] {
            r.append(entry(a), &mut s).unwrap();
        }
        let mut free = false;
        let made = make_with(
            &home,
            None,
            7,
            crate::cron::utc(2026, 12, 17, 9, 5),
            &mut || {
                // The record is copied: an append is not kept waiting for the database's copy.
                // A program that another test starts at this moment holds it too, until it runs: so for a second.
                let lock = fs::File::open(home.join("record/ledger.ndjson.lock")).unwrap();
                free = (0..100).any(|_| {
                    let now = rustix::fs::FlockOperation::NonBlockingLockExclusive;
                    rustix::fs::flock(&lock, now).is_ok() || {
                        std::thread::sleep(std::time::Duration::from_millis(10));
                        false
                    }
                });
                drop(lock);
                if free {
                    r.append(entry("three"), &mut s).unwrap();
                }
            },
        )
        .unwrap();
        assert!(
            free,
            "the record's lock was held after the record was copied"
        );
        // The backup's anchor copy holds the entries its record holds, and not the one appended after.
        let b = home.join(FOLDER).join(&made.name);
        let anchors = store::Store::open_read_only(&crate::paths::db_file(&b))
            .unwrap()
            .anchors()
            .unwrap();
        let report =
            ledger::report::verify(&crate::paths::record_file(&b), Some(&anchors)).unwrap();
        assert!(report.ok, "{:?}", report.problems);
        assert_eq!(anchors.len(), 2);
    }

    #[test]
    fn the_steps_that_wait_to_go_into_the_record_are_taken_along_and_the_backups_check_says_so() {
        use ledger::waiting;
        let t = testdir::TestDir::new("wr-backup", "waiting");
        let home = data_folder(t.path());
        let file = crate::paths::record_file(&home);
        let mut s = store::Store::open(&crate::paths::db_file(&home)).unwrap();
        let step = |n: u64| waiting::Step {
            id: format!("{n:032x}"),
            at: n,
            actor: "person".into(),
            action: "task.archive".into(),
            subject: "task/1".into(),
            detail: ledger::json::Map::new(),
            maybe: None,
        };
        // The first is in the record already, and only not yet out of the file: it does not wait.
        let steps = [step(1), step(2), step(3)];
        let entry = ledger::NewEntry {
            org: "local",
            actor: "person",
            action: "task.archive",
            subject: "task/1",
            detail: steps[0].entry_detail(),
        };
        ledger::Record::new(&file).append(entry, &mut s).unwrap();
        waiting::save(&file, steps.iter()).unwrap();
        // One that was being written as the backup is made is no part of it.
        fs::write(waiting::new_file_of(&file), "half").unwrap();
        let made = make(&home, None, 7, crate::cron::utc(2026, 12, 17, 9, 5)).unwrap();
        let b = home.join(FOLDER).join(&made.name);
        let copy = crate::paths::record_file(&b);
        assert_eq!(waiting::read(&copy), waiting::read(&file));
        assert!(!waiting::new_file_of(&copy).exists());
        let check = |json: &[&str]| {
            let mut args = vec!["verify", "--home", b.to_str().unwrap()];
            args.extend(json);
            let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
            crate::record::run(&args, &mut std::io::empty())
        };
        let said = check(&[]);
        assert_eq!(said.code, 0, "{}", said.stderr);
        assert!(
            said.stdout.contains("WAITING: 2 step(s)"),
            "{}",
            said.stdout
        );
        assert!(check(&["--json"]).stdout.contains("\"waiting\": 2,"));
        // A damaged one is named, and the check does not pass.
        let hurt = fs::read_to_string(waiting::file_of(&copy)).unwrap();
        fs::write(waiting::file_of(&copy), hurt + "{\n").unwrap();
        let said = check(&[]);
        assert_eq!(said.code, 3);
        assert!(
            said.stdout.contains("DAMAGED: 1 line(s)"),
            "{}",
            said.stdout
        );
    }

    #[test]
    fn the_backup_just_made_is_never_the_one_removed() {
        // A backup made while the clock was ahead is named later than the one made now; keeping the newest by name
        // removed the one just made.
        let t = testdir::TestDir::new("wr-backup", "keep-the-new-one");
        let home = data_folder(t.path());
        fs::create_dir_all(home.join(FOLDER).join("20991231-000000")).unwrap();
        let made = make(&home, None, 1, crate::cron::utc(2026, 12, 17, 9, 5)).unwrap();
        assert!(home.join(FOLDER).join(&made.name).is_dir());
        assert_eq!(
            list(&home).into_iter().map(|(_, n)| n).collect::<Vec<_>>(),
            std::slice::from_ref(&made.name)
        );
        assert_eq!(made.removed, ["20200101-000000", "20991231-000000"]);
    }

    #[test]
    fn a_settings_entry_that_cannot_be_copied_is_left_out_and_the_backup_is_made() {
        // A folder nested so deep that its path in the backup is longer than a path can be: that one entry cannot be
        // copied (as an unreadable one cannot), and the rest of the backup is still made.
        let t = testdir::TestDir::new("wr-backup", "settings-cannot-copy");
        let home = data_folder(t.path());
        let settings = t.path().join("settings");
        let mut deep = settings.join("deep");
        while deep.as_os_str().len() < 3980 {
            deep = deep.join("d".repeat(100));
        }
        // Just under the longest path there can be (4096 with its end), however long the test's own folder is named.
        deep = deep.join("d".repeat(4089 - deep.as_os_str().len()));
        fs::create_dir_all(&deep).unwrap();
        fs::write(settings.join("config.toml"), "# mine\n").unwrap();
        let made = make(
            &home,
            Some(&settings.join("config.toml")),
            7,
            crate::cron::utc(2026, 12, 17, 9, 5),
        )
        .unwrap();
        let folder = home.join(FOLDER).join(&made.name);
        assert_eq!(
            fs::read_to_string(folder.join("settings/config.toml")).unwrap(),
            "# mine\n"
        );
        assert!(
            made.left_out.len() == 1 && made.left_out[0].starts_with("settings/deep"),
            "{:?}",
            made.left_out
        );
    }

    #[test]
    fn what_is_left_out_of_a_backup_is_said() {
        let t = testdir::TestDir::new("wr-backup", "left-out");
        let home = data_folder(t.path());
        let settings = t.path().join("settings");
        fs::create_dir_all(&settings).unwrap();
        fs::write(t.path().join("mine.toml"), "# mine\n").unwrap();
        std::os::unix::fs::symlink(t.path().join("mine.toml"), settings.join("config.toml"))
            .unwrap();
        fs::File::create(settings.join("big.bin"))
            .unwrap()
            .set_len(MOST_FILE + 1)
            .unwrap();
        let made = make(
            &home,
            Some(&settings.join("config.toml")),
            7,
            crate::cron::utc(2026, 12, 17, 9, 5),
        )
        .unwrap();
        let mut said = made.left_out.clone();
        said.sort();
        assert_eq!(
            said,
            [
                "settings/big.bin: larger than 16 MiB",
                "settings/config.toml: a link, which is not followed"
            ]
        );
    }

    #[test]
    fn a_database_copy_that_would_fill_the_disk_is_refused() {
        assert!(room_for(1 << 30, Some(2 << 30)).is_ok());
        assert!(room_for(1 << 30, None).is_ok());
        let e = room_for(1 << 30, Some((1 << 30) + (1 << 20))).unwrap_err();
        assert!(e.contains("not room on the disk"), "{e}");
        assert!(room_for(0, Some(1 << 20)).is_err());
    }

    #[test]
    fn a_backup_left_half_made_is_removed_by_the_next() {
        let t = testdir::TestDir::new("wr-backup", "stale-partial");
        let home = data_folder(t.path());
        let stale = home.join(FOLDER).join(".partial-20261201-000000");
        fs::create_dir_all(&stale).unwrap();
        make(&home, None, 7, crate::cron::utc(2026, 12, 17, 9, 5)).unwrap();
        assert!(!stale.exists());
    }

    #[test]
    fn a_settings_folder_named_another_way_still_leaves_the_data_folder_out() {
        // The settings folder holds the data folder, and is named by a path that is not its real one (a relative
        // `WORKROOM_CONFIG`, a link, `..`): the data folder's keys and earlier backups are still left out.
        let t = testdir::TestDir::new("wr-backup", "settings-other-name");
        let home = data_folder(t.path());
        fs::write(t.path().join("config.toml"), "# mine\n").unwrap();
        fs::create_dir_all(t.path().join("sub")).unwrap();
        let settings = t.path().join("sub").join("..").join("config.toml");
        let made = make(
            &home,
            Some(&settings),
            7,
            crate::cron::utc(2026, 12, 17, 9, 5),
        )
        .unwrap();
        let got = files_in(&home.join(FOLDER).join(&made.name).join("settings"));
        assert_eq!(got, ["config.toml"]);
    }

    #[test]
    fn a_settings_file_in_the_data_folder_is_backed_up() {
        let t = testdir::TestDir::new("wr-backup", "settings-in-data");
        let home = data_folder(t.path());
        fs::write(home.join("config.toml"), "# mine\n").unwrap();
        fs::create_dir_all(home.join("prompts")).unwrap();
        fs::write(home.join("prompts/build.md"), "build it").unwrap();
        let file = home.join("config.toml");
        let made = make(&home, Some(&file), 7, crate::cron::utc(2026, 12, 17, 9, 5)).unwrap();
        let got = files_in(&home.join(FOLDER).join(&made.name).join("settings"));
        assert_eq!(got, ["config.toml", "prompts/build.md"]);
    }

    /// What the built-in organization has beside the settings file is the same whatever state that file is in.
    #[test]
    fn all_that_is_read_beside_a_settings_file_that_cannot_be_read_is_backed_up() {
        let t = testdir::TestDir::new("wr-backup", "goals");
        let home = data_folder(t.path());
        let settings = t.path().join("settings");
        let mut beside: Vec<String> = crate::orgs::PARTS
            .iter()
            .map(|part| match *part {
                "org.md" => part.to_string(),
                "workspaces" => format!("{part}/marketing/workspace.md"),
                _ => format!("{part}/front-end.md"),
            })
            .collect();
        beside.push("orgs/studio/goals/first.md".into());
        for f in &beside {
            fs::create_dir_all(settings.join(f).parent().unwrap()).unwrap();
            fs::write(settings.join(f), "the person's words\n").unwrap();
        }
        // A word mistyped by hand, and not seen yet.
        let file = settings.join("config.toml");
        fs::write(&file, "prot = 7500\n").unwrap();
        let made = make(&home, Some(&file), 7, crate::cron::utc(2026, 12, 17, 9, 5)).unwrap();
        let got = files_in(&home.join(FOLDER).join(&made.name).join("settings"));
        beside.push("config.toml".into());
        beside.sort();
        assert_eq!(got, beside, "left out: {:?}", made.left_out);
        assert!(got.contains(&"goals/front-end.md".to_string()));
    }

    /// Fill a settings folder with what must never be in a backup beside what must, and give the backup's copy of it
    /// and what was made.
    fn backed_up_with_secrets(home: &Path, dir: &Path) -> (Vec<String>, Made) {
        // The file https.key names has a name and words that say nothing of a key: only the setting does.
        let config = format!(
            "[https]\ncert = \"{0}/own/cert.crt\"\nkey = \"{0}/own/plain\"\n\n[agent]\nlogin_file = \"{0}/login\"\n",
            dir.display()
        );
        // Joined here, so that no line of this file looks like a key to a check that reads it.
        let old_key = format!("{0}BEGIN {1}{0}\nsecret", "-----", "PRIVATE KEY");
        for (f, text) in [
            ("config.toml", config.as_str()),
            ("org.md", "notes"),
            ("prompts/page-password.md", "about a PRIVATE KEY"),
            ("https/authority.key", "secret"),
            ("https/authority.crt", "public"),
            ("https/server.key", "secret"),
            ("page-password", "secret"),
            ("page-account", "secret"),
            ("page-sessions", "secret"),
            ("page-backup-code", "secret"),
            (".page-password.12.new", "secret"),
            (".page-backup-code.12.new", "secret"),
            ("own/cert.crt", "public"),
            ("own/plain", "secret"),
            ("own/plain.old", old_key.as_str()),
            ("login", "secret"),
            ("prompts/.credentials.json", "secret"),
        ] {
            fs::create_dir_all(dir.join(f).parent().unwrap()).unwrap();
            fs::write(dir.join(f), text).unwrap();
        }
        let now = crate::cron::utc(2026, 12, 17, 9, 5);
        let made = make(home, Some(&dir.join("config.toml")), 7, now).unwrap();
        let folder = home.join(FOLDER).join(&made.name);
        for f in files_in(&folder) {
            let bytes = fs::read(folder.join(&f)).unwrap();
            assert!(!bytes.starts_with(b"secret"), "{f} is in the backup");
        }
        assert!(made.left_out.is_empty(), "{:?}", made.left_out);
        (files_in(&folder.join("settings")), made)
    }

    #[test]
    fn the_secrets_of_the_settings_folder_are_never_in_a_backup_wherever_it_is() {
        let t = testdir::TestDir::new("wr-backup", "secrets");
        // Beside the data folder, in it, and holding it.
        for (n, place) in ["settings", "home/mine", "."].into_iter().enumerate() {
            let base = t.path().join(format!("case-{n}"));
            let home = data_folder(&base);
            let dir = base.join(place);
            fs::create_dir_all(&dir).unwrap();
            let (got, made) = backed_up_with_secrets(&home, &dir);
            let kept = [
                "config.toml",
                "org.md",
                "own/cert.crt",
                "prompts/page-password.md",
            ];
            assert_eq!(got, kept, "{place}");
            let never = [
                "settings/.page-backup-code.12.new",
                "settings/.page-password.12.new",
                "settings/https",
                "settings/login",
                "settings/own/plain",
                "settings/own/plain.old",
                "settings/page-account",
                "settings/page-backup-code",
                "settings/page-password",
                "settings/page-sessions",
                "settings/prompts/.credentials.json",
            ];
            assert_eq!(made.never, never, "{place}");
        }
        // The data folder itself.
        let home = data_folder(&t.path().join("same"));
        let (got, made) = backed_up_with_secrets(&home, &home);
        assert_eq!(got, ["config.toml", "org.md", "prompts/page-password.md"]);
        let never = [
            "settings/https",
            "settings/page-account",
            "settings/page-backup-code",
            "settings/page-password",
            "settings/page-sessions",
            "settings/prompts/.credentials.json",
        ];
        assert_eq!(made.never, never);
    }

    #[test]
    fn secrets_are_known_through_links_and_an_unreadable_settings_file() {
        use std::os::unix::fs::symlink;
        let t = testdir::TestDir::new("wr-backup", "secrets-links");
        let home = data_folder(t.path());
        let dir = t.path().join("settings");
        fs::create_dir_all(dir.join("certs")).unwrap();
        fs::write(dir.join("certs/one"), "secret").unwrap();
        fs::write(dir.join("pw"), "secret").unwrap();
        fs::write(dir.join("config.toml"), "# mine\n").unwrap();
        // The folder and the password are links to other names in the settings folder, itself named through a link.
        symlink(dir.join("certs"), dir.join("https")).unwrap();
        symlink("pw", dir.join("page-password")).unwrap();
        symlink(&dir, t.path().join("other")).unwrap();
        let file = t.path().join("other/config.toml");
        let made = make(&home, Some(&file), 7, crate::cron::utc(2026, 12, 17, 9, 5)).unwrap();
        let settings = |made: &Made| files_in(&home.join(FOLDER).join(&made.name).join("settings"));
        assert_eq!(settings(&made), ["config.toml"]);
        assert!(made.left_out.is_empty(), "{:?}", made.left_out);

        // What the settings point to is not known: only the entries Workroom has itself are copied, and it is said.
        fs::write(dir.join("config.toml"), "https.key = \n").unwrap();
        fs::write(dir.join("mykey"), "secret").unwrap();
        let made = make(&home, Some(&file), 7, crate::cron::utc(2026, 12, 18, 9, 5)).unwrap();
        assert_eq!(settings(&made), ["config.toml"]);
        assert!(
            made.left_out.len() == 1 && made.left_out[0].contains("could not be read"),
            "{:?}",
            made.left_out
        );
    }

    #[test]
    fn the_readme_says_what_is_never_in_a_backup_and_what_to_do() {
        for words in [
            "`workroom password set`",
            "makes new ones by\n  itself",
            "must trust the new\n  one",
            "https.key",
        ] {
            assert!(README.contains(words), "{words}");
        }
        // Every file the sign-in keeps, also one that is added later.
        for name in signin::FILES {
            assert!(README.contains(&format!("({name})")), "{name}");
        }
    }

    /// `signin::FILES` is all that crate keeps (its own test says so): none of them is ever in a backup, where they are kept,
    /// moved to another folder of the settings, or half written.
    #[test]
    fn every_file_of_the_sign_in_is_known_for_a_secret() {
        let t = testdir::TestDir::new("wr-backup", "sign-in-files");
        let settings = t.path().join("config.toml");
        let secrets = secrets::Secrets::of(&settings, None, None);
        for name in signin::FILES {
            assert!(secrets::beside(&settings).contains(&t.path().join(name)));
            for at in [
                name.to_string(),
                format!("old/{name}"),
                format!(".{name}.7.new"),
            ] {
                assert!(secrets.is_at(&t.path().join(&at), false), "{at}");
            }
        }
    }

    #[test]
    fn a_backups_name_is_its_time() {
        let t = crate::cron::utc(2026, 12, 17, 9, 5);
        assert_eq!(name_of(t), "20261217-090500");
        assert_eq!(time_of("20261217-090500"), Some(t));
        assert_eq!(time_of(".partial-20261217-090500"), None);
        assert_eq!(time_of("notes"), None);
    }
}
