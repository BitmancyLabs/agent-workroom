//! Writing files and making folders the way every part of Workroom does: a file is written whole, beside where it
//! goes, then moved into place, so a reader never sees half of it; a private file is private from the moment it
//! exists; a private folder is for this user alone, even one that was there already.

use std::fs::{DirBuilder, OpenOptions, Permissions};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// How [`write_atomic`] writes.
#[derive(Clone, Copy, Debug, Default)]
pub struct WriteOpts<'a> {
    /// Readable by its owner alone (mode 0600) from the moment the new file is made.
    pub private: bool,
    /// Written to the disk before it is moved into place.
    pub fsync: bool,
    /// The folder the new file is written in before it is moved; the file's own folder when `None`. It must be on
    /// the same file system.
    pub temp_in: Option<&'a Path>,
}

impl WriteOpts<'_> {
    /// Readable as the file it replaces was, and a file that was not there as any new one; not waited for.
    pub const PLAIN: WriteOpts<'static> = WriteOpts {
        private: false,
        fsync: false,
        temp_in: None,
    };
    /// For its owner alone, and on the disk before it is in place.
    pub const PRIVATE: WriteOpts<'static> = WriteOpts {
        private: true,
        fsync: true,
        temp_in: None,
    };
}

/// A path in `dir` that nothing is at: `name`, or `name-2`, `name-3` and so on when that is taken, also by a link that
/// leads nowhere. For a folder set aside under a name made from the time, which two in one second share.
pub fn free_name(dir: &Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if first.symlink_metadata().is_err() {
        return first;
    }
    (2u32..)
        .map(|n| dir.join(format!("{name}-{n}")))
        .find(|p| p.symlink_metadata().is_err())
        .unwrap_or(first)
}

/// Write `bytes` to `path` whole: to a new file named with this process's id (made fresh, never one that was
/// there), then moved into place. The new file is removed when anything fails. The folder must exist.
///
/// Who may read and write the file stays as it was: a file its owner closed to others is closed from the moment the new
/// one is made ([`Mode`]), except that a `private` one is for its owner alone whatever was there.
pub fn write_atomic(path: &Path, bytes: &[u8], opts: WriteOpts) -> std::io::Result<()> {
    let name = path
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let dir = opts
        .temp_in
        .or_else(|| path.parent().filter(|d| !d.as_os_str().is_empty()))
        .unwrap_or(Path::new("."));
    let new = dir.join(format!(".{name}.{}.new", std::process::id()));
    // One left by an earlier process with this id is no use to anyone; a link put there is removed, not followed.
    let _ = std::fs::remove_file(&new);
    let mode = if opts.private {
        Mode::Made(0o600)
    } else {
        Mode::of(path)
    };
    let written = create_new(&new, mode.to_make())
        .and_then(|mut f| {
            mode.keep(&f);
            f.write_all(bytes)?;
            if opts.fsync {
                f.sync_all()?;
            }
            Ok(())
        })
        .and_then(|_| std::fs::rename(&new, path));
    if written.is_err() {
        let _ = std::fs::remove_file(&new);
    }
    written
}

/// The mode of the file [`write_atomic`] makes.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Mode {
    /// Made with this, less what the process leaves out of every new file (its umask).
    Made(u32),
    /// That of the plain file it replaces, whole, with the group it had.
    As { bits: u32, group: u32 },
}

impl Mode {
    /// For a file that replaces the one at `path`. A link there is replaced itself: the new file gets no right that the
    /// file it led to had not. What can't be looked at counts as closed to others.
    fn of(path: &Path) -> Mode {
        let absent = |e: &std::io::Error| e.kind() == std::io::ErrorKind::NotFound;
        match path.symlink_metadata() {
            Ok(m) if m.is_file() => Mode::As {
                bits: m.mode() & 0o777,
                group: m.gid(),
            },
            Ok(_) => match path.metadata() {
                // It may be of another group than the new one will be.
                Ok(m) => Mode::Made(m.mode() & 0o606),
                Err(e) if absent(&e) => Mode::Made(0o666),
                Err(_) => Mode::Made(0o600),
            },
            Err(e) if absent(&e) => Mode::Made(0o666),
            Err(_) => Mode::Made(0o600),
        }
    }

    /// What the new file is made with: never more than it will have, and its owner can write it.
    fn to_make(self) -> u32 {
        match self {
            Mode::Made(bits) => bits,
            // The group's rights come once it is the group that had them.
            Mode::As { bits, .. } => bits & 0o707 | 0o200,
        }
    }

    /// Give the new file `f` the mode whole. Where it can't be of the group that the old one was of, its group may do what
    /// everybody may. A disk that keeps no modes leaves it as it was made, which is never more.
    fn keep(self, f: &std::fs::File) {
        let Mode::As { bits, group } = self else {
            return;
        };
        let same = f.metadata().is_ok_and(|m| m.gid() == group)
            || std::os::unix::fs::fchown(f, None, Some(group)).is_ok();
        let all = bits & 0o007;
        let bits = if same {
            bits
        } else {
            bits & 0o707 | (bits & (all << 3))
        };
        let _ = f.set_permissions(Permissions::from_mode(bits));
    }
}

/// Make a file that was not there, for writing, with this mode from the start.
fn create_new(path: &Path, mode: u32) -> std::io::Result<std::fs::File> {
    OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(mode)
        .open(path)
}

/// Make a folder, and those above it, for this user alone (0700). One that was there already is closed to others
/// too.
pub fn private_dir(dir: &Path) -> Result<(), String> {
    DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
    std::fs::set_permissions(dir, Permissions::from_mode(0o700))
        .map_err(|e| format!("cannot set {} to this user alone: {e}", dir.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> testdir::TestDir {
        testdir::TestDir::new("wr-fsutil", name)
    }

    fn leftovers(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|n| n.ends_with(".new"))
            .collect()
    }

    #[test]
    fn a_name_that_is_taken_gets_a_number_and_what_has_it_stays() {
        let dir = temp("free-name");
        assert_eq!(free_name(&dir, "s1-kept-7"), dir.join("s1-kept-7"));
        std::fs::create_dir_all(dir.join("s1-kept-7/work")).unwrap();
        std::os::unix::fs::symlink("nowhere", dir.join("s1-kept-7-2")).unwrap();
        std::fs::create_dir(dir.join("s1")).unwrap();
        let free = free_name(&dir, "s1-kept-7");
        assert_eq!(free, dir.join("s1-kept-7-3"));
        // A folder moves there, where the taken name would have refused it.
        assert!(std::fs::rename(dir.join("s1"), dir.join("s1-kept-7")).is_err());
        std::fs::rename(dir.join("s1"), &free).unwrap();
        assert!(dir.join("s1-kept-7/work").is_dir() && free.is_dir());
    }

    #[test]
    fn a_private_file_is_made_private_and_replaces_the_old_one() {
        let dir = temp("private");
        let file = dir.join("secret.json");
        std::fs::write(&file, "old").unwrap();
        std::fs::set_permissions(&file, Permissions::from_mode(0o644)).unwrap();
        write_atomic(&file, b"new", WriteOpts::PRIVATE).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "new");
        assert_eq!(std::fs::metadata(&file).unwrap().mode() & 0o777, 0o600);
        assert!(leftovers(&dir).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_file_keeps_who_may_read_and_write_it() {
        let dir = temp("keeps");
        let file = dir.join("settings.toml");
        let mode = |p: &Path| std::fs::metadata(p).unwrap().mode() & 0o7777;
        for bits in [0o600, 0o640, 0o664, 0o444, 0o755, 0o4644] {
            std::fs::write(&file, "old").unwrap();
            std::fs::set_permissions(&file, Permissions::from_mode(bits)).unwrap();
            assert_eq!(Mode::of(&file).to_make() & 0o577 & !bits, 0, "{bits:o}");
            write_atomic(&file, b"new", WriteOpts::PLAIN).unwrap();
            assert_eq!(std::fs::read_to_string(&file).unwrap(), "new");
            assert_eq!(mode(&file), bits & 0o777, "{bits:o}");
            std::fs::remove_file(&file).unwrap();
        }
        // One that was not there is made as any new file is.
        write_atomic(&file, b"new", WriteOpts::PLAIN).unwrap();
        std::fs::write(dir.join("any"), "").unwrap();
        assert_eq!(mode(&file), mode(&dir.join("any")));
        // A link is replaced, by a file with no right more than the one it led to.
        std::fs::set_permissions(&file, Permissions::from_mode(0o600)).unwrap();
        let link = dir.join("link");
        std::os::unix::fs::symlink(&file, &link).unwrap();
        write_atomic(&link, b"linked", WriteOpts::PLAIN).unwrap();
        assert!(link.symlink_metadata().unwrap().is_file());
        assert_eq!(
            (mode(&link), std::fs::read_to_string(&file).unwrap()),
            (0o600, "new".into())
        );
        assert!(leftovers(&dir).is_empty());
    }

    #[test]
    fn the_new_file_is_private_from_the_moment_it_is_made() {
        let dir = temp("made");
        let new = dir.join(".x.new");
        // One already there with the name is replaced by one made fresh: it does not keep its mode.
        std::fs::write(&new, "stale").unwrap();
        std::fs::set_permissions(&new, Permissions::from_mode(0o644)).unwrap();
        let _ = std::fs::remove_file(&new);
        let f = create_new(&new, 0o600).unwrap();
        // Nothing has been written or set yet: the mode is the one it was made with.
        assert_eq!(f.metadata().unwrap().mode() & 0o777, 0o600);
        drop(f);
        // A file there already is not opened: what is written is never added to one made by someone else.
        assert!(create_new(&new, 0o600).is_err());
        // When the move fails, the new file is removed.
        let gone = dir.join("no-such-folder").join("x");
        let opts = WriteOpts {
            temp_in: Some(&dir),
            ..WriteOpts::PRIVATE
        };
        std::fs::remove_file(&new).unwrap();
        assert!(write_atomic(&gone, b"secret", opts).is_err());
        assert!(leftovers(&dir).is_empty(), "{:?}", leftovers(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_new_file_can_be_written_in_another_folder() {
        let dir = temp("plain");
        let aside = temp("plain-aside");
        let file = dir.join("only.json");
        let opts = WriteOpts {
            temp_in: Some(&aside),
            ..WriteOpts::PLAIN
        };
        write_atomic(&file, b"{}", opts).unwrap();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "{}");
        // Nothing but the file itself ever was in its folder.
        let names: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(names, vec![std::ffi::OsString::from("only.json")]);
        assert!(leftovers(&aside).is_empty());
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&aside);
    }

    #[test]
    fn a_private_folder_is_closed_again() {
        let dir = temp("dir");
        let inner = dir.join("a").join("b");
        private_dir(&inner).unwrap();
        assert_eq!(std::fs::metadata(&inner).unwrap().mode() & 0o777, 0o700);
        std::fs::set_permissions(&inner, Permissions::from_mode(0o755)).unwrap();
        private_dir(&inner).unwrap();
        assert_eq!(std::fs::metadata(&inner).unwrap().mode() & 0o777, 0o700);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
