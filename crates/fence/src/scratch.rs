//! The scratch folder of one sandbox: what its programs see as `/tmp` and `/var/tmp`, on the disk.
//!
//! The sandbox's root is kept in memory. Scratch files there can be gigabytes (a build, an unpacked download, a film
//! that is exported), and each of them took the computer's memory until the sandbox ended. So the two folders are
//! folders on the disk, shown to one sandbox and to nothing else:
//!
//! - **New for each command.** [`make`] makes `ROOT/NAME/` with `tmp` and `var-tmp` in it, under a name nothing has.
//!   Nothing is there before the program, and no second sandbox is ever shown the same one.
//! - **Closed to others.** `ROOT` and `ROOT/NAME` are this user's alone (0700), so nobody else on this computer gets to
//!   what is in them: not to a socket, nor to a file with the set-user-ID bit. `tmp` and `var-tmp` themselves have the
//!   bits programs look for on a `/tmp` (1777). The sandbox is shown these two and never the folders above them, so its
//!   programs cannot change those bits or put a link in the place of either.
//! - **Gone when the command is.** Dropping [`Scratch`] takes the folder away by `remove`'s rules: one name at a time
//!   through handles, no link followed, a folder left without permission bits opened up first.
//! - **Leftovers go at the next start.** A stop that no code sees (a kill, a power cut) leaves the folder. Each run of
//!   Workroom has a `ROOT` of its own ([`Root`]), with a file in it that says who made it, and keeps that file locked.
//!   [`clear_left`] deletes only a folder that has the file, and only when nobody holds the lock: a folder of the
//!   person's stays whatever it is called, and so does one that another running Workroom uses. The kernel lets go of
//!   the lock when the process that holds it is gone, however it ended.

use std::ffi::{OsStr, OsString};
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::OwnedFd;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::sys::{self, Kind};

/// What the sandbox sees as `/tmp`, in its scratch folder.
pub const TMP: &str = "tmp";
/// What it sees as `/var/tmp`.
pub const VAR_TMP: &str = "var-tmp";

/// How often, and how far apart, a folder is tried to be cleared: a program that was just killed may be on its way out.
const TRIES: u32 = 30;
const BETWEEN: Duration = Duration::from_millis(100);

/// What the folder of one run of Workroom is called: this and a number.
const ROOT_PREFIX: &str = "workroom-scratch-";
/// The file in it that says who made it, and that the run keeps locked. It has this name only once it is locked.
const MARK: &str = ".made-by-workroom";
const MARK_NEW: &str = ".made-by-workroom.new";
const MARK_TEXT: &str =
    "Workroom made this folder for the scratch files of its sandboxes, and deletes it with all that is in it.\n";

/// Folders held open at once while sizes are read; what lies deeper is not counted.
const DEEPEST: usize = 64;

/// One sandbox's scratch folder. It is removed when this is dropped.
#[derive(Debug)]
pub struct Scratch {
    root: PathBuf,
    name: OsString,
}

fn other(what: String) -> io::Error {
    io::Error::other(what)
}

/// The folder at `path` opened with no link followed, when it is this user's and closed to everyone else.
fn open_private(path: &Path) -> io::Result<OwnedFd> {
    let dir = sys::open_dir_readable(path)?;
    let meta = sys::meta_of(&dir)?;
    if meta.uid != sys::uid() || meta.mode & 0o077 != 0 {
        return Err(other(format!(
            "{} must be this user's alone (mode 0700)",
            path.display()
        )));
    }
    Ok(dir)
}

/// Make a new, empty scratch folder under `root` (made when it is not there), named `name` or, where something has that
/// name, `name` and a number.
pub fn make(root: &Path, name: &str) -> io::Result<Scratch> {
    match std::fs::DirBuilder::new().mode(0o700).create(root) {
        Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(e),
        _ => {}
    }
    let top = open_private(root)?;
    let mut tries = 0u32;
    let name = loop {
        let one = OsString::from(match tries {
            0 => name.to_string(),
            n => format!("{name}-{n}"),
        });
        match sys::mkdir_at(&top, &one, 0o700) {
            Ok(()) => break one,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists && tries < 1000 => tries += 1,
            Err(e) => return Err(e),
        }
    };
    // From here on a failure takes away what was made.
    let made = Scratch {
        root: root.to_path_buf(),
        name,
    };
    let dir = sys::open_pinned_dir(&sys::pin_at(&top, &made.name)?)?;
    for part in [TMP, VAR_TMP] {
        sys::mkdir_at(&dir, part.as_ref(), 0o700)?;
        sys::set_mode_pinned(&sys::pin_at(&dir, part.as_ref())?, 0o1777)?;
    }
    Ok(made)
}

impl Scratch {
    /// The folder that holds `tmp` and `var-tmp`.
    pub fn dir(&self) -> PathBuf {
        self.root.join(&self.name)
    }

    fn clear(&self) -> io::Result<()> {
        match open_private(&self.root) {
            // Its session was discarded first, and took the root with it.
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(()),
            root => clear_in(&root?, &self.name),
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        for left in (0..TRIES).rev() {
            match self.clear() {
                Ok(()) => return,
                Err(_) if left > 0 => std::thread::sleep(BETWEEN),
                Err(e) => eprintln!(
                    "workroom-fence: the scratch folder {} could not be cleared ({e}); the next start clears it",
                    self.dir().display()
                ),
            }
        }
    }
}

/// Take the entry `name` out of the folder `top`, whatever it is, with everything in it. A link goes, and what it
/// points at is not touched. Nothing there is no error.
fn clear_in(top: &OwnedFd, name: &OsStr) -> io::Result<()> {
    let Some(meta) = sys::meta_at(top, name)? else {
        return Ok(());
    };
    if meta.kind != Kind::Dir {
        return sys::unlink_at(top, name);
    }
    let dir = sys::open_pinned_dir(&sys::pin_at(top, name)?)?;
    crate::remove::empty_dir(&dir)?;
    sys::rmdir_at(top, name)
}

/// The folder one run of Workroom keeps its sandboxes' scratch folders in. While this is held, no other run deletes it.
#[derive(Debug)]
pub struct Root {
    dir: PathBuf,
    /// The locked file. It is closed on exec, so no program this process starts goes on holding the lock.
    lock: File,
}

impl Root {
    /// Make a new one in the folder `parent`, under a name nothing has.
    pub fn make(parent: &Path) -> io::Result<Root> {
        let top = sys::open_dir_readable(parent)?;
        let name = loop {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_nanos());
            let name = OsString::from(format!("{ROOT_PREFIX}{nanos}"));
            match sys::mkdir_at(&top, &name, 0o700) {
                Ok(()) => break name,
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(e),
            }
        };
        match marked(&top, &name) {
            Ok(lock) => Ok(Root {
                dir: parent.join(&name),
                lock,
            }),
            Err(e) => {
                // Only what was made just now: the unfinished file, and the folder when it is empty then.
                if let Ok(dir) = sys::pin_at(&top, &name) {
                    let _ = sys::unlink_at(&dir, MARK_NEW.as_ref());
                }
                let _ = sys::rmdir_at(&top, &name);
                Err(e)
            }
        }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Whether the folder is still there with the file that is locked: a person may have deleted it.
    pub fn is_there(&self) -> bool {
        match (
            std::fs::symlink_metadata(self.dir.join(MARK)),
            self.lock.metadata(),
        ) {
            (Ok(there), Ok(held)) => there.dev() == held.dev() && there.ino() == held.ino(),
            _ => false,
        }
    }
}

/// Put the file that says who made it into the new folder `name`, locked before it gets its name, so that no other run
/// ever finds it without its lock; and on the disk before anything else is put there, so that a power cut leaves no
/// scratch files that nobody knows for Workroom's.
fn marked(top: &OwnedFd, name: &OsStr) -> io::Result<File> {
    let dir = sys::open_pinned_dir(&sys::pin_at(top, name)?)?;
    let mut mark = sys::create_at(&dir, MARK_NEW.as_ref(), 0o600)?;
    if !sys::lock_now(&mark)? {
        return Err(other("its new file is locked by another program".into()));
    }
    mark.write_all(MARK_TEXT.as_bytes())?;
    mark.sync_all()?;
    sys::rename_new_at(&dir, MARK_NEW.as_ref(), &dir, MARK.as_ref())?;
    File::from(dir).sync_all()?;
    Ok(mark)
}

/// The file in the folder `dir` that says Workroom made it; `None` where there is none with just these words.
fn mark_in(dir: &OwnedFd) -> io::Result<Option<File>> {
    match sys::meta_at(dir, MARK.as_ref())? {
        Some(meta) if meta.kind == Kind::File && meta.uid == sys::uid() => {}
        _ => return Ok(None),
    }
    let pin = sys::pin_at(dir, MARK.as_ref())?;
    if sys::meta_of(&pin)?.kind != Kind::File {
        return Ok(None);
    }
    let file = sys::open_pinned_file(&pin)?;
    let mut said = Vec::new();
    (&file)
        .take(MARK_TEXT.len() as u64 + 1)
        .read_to_end(&mut said)?;
    Ok((said == MARK_TEXT.as_bytes()).then_some(file))
}

/// What [`clear_left`] did not delete.
#[derive(Debug, Default)]
pub struct Left {
    /// How many folders a running Workroom uses.
    pub in_use: usize,
    /// What has a name like Workroom's folders and was not made by it, as far as can be seen.
    pub not_ours: Vec<PathBuf>,
    /// What could not be deleted, or not looked at, and why.
    pub failed: Vec<(PathBuf, io::Error)>,
}

/// Delete the folders in `parent` that earlier runs of Workroom made for scratch files and left there ([`Root`]).
pub fn clear_left(parent: &Path) -> io::Result<Left> {
    let top = sys::open_dir_readable(parent)?;
    let mut left = Left::default();
    for name in sys::names_in(&top, u64::MAX)? {
        let named = name
            .to_str()
            .and_then(|n| n.strip_prefix(ROOT_PREFIX))
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()));
        if !named {
            continue;
        }
        match clear_root(&top, &name) {
            Ok(Cleared::Gone) => {}
            Ok(Cleared::InUse) => left.in_use += 1,
            Ok(Cleared::NotOurs) => left.not_ours.push(parent.join(&name)),
            Err(e) => left.failed.push((parent.join(&name), e)),
        }
    }
    Ok(left)
}

enum Cleared {
    Gone,
    InUse,
    NotOurs,
}

fn clear_root(top: &OwnedFd, name: &OsStr) -> io::Result<Cleared> {
    match sys::meta_at(top, name)? {
        None => return Ok(Cleared::Gone),
        Some(meta) if meta.kind == Kind::Dir && meta.uid == sys::uid() => {}
        Some(_) => return Ok(Cleared::NotOurs),
    }
    let dir = sys::open_pinned_dir(&sys::pin_at(top, name)?)?;
    let Some(mark) = mark_in(&dir)? else {
        return Ok(Cleared::NotOurs);
    };
    // Held until the folder is gone, so that two starts at once do not both delete it.
    if !sys::lock_now(&mark)? {
        return Ok(Cleared::InUse);
    }
    // The file goes last: a deletion that is cut short is gone on with at the next start.
    for inside in sys::names_in(&dir, u64::MAX)? {
        if inside != MARK {
            clear_in(&dir, &inside)?;
        }
    }
    clear_in(&dir, MARK.as_ref())?;
    match sys::rmdir_at(top, name) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(Cleared::Gone),
    }
}

/// How many bytes of the disk the files below the folder `dir` take, looking at `at_most` entries. Programs may be
/// writing there: every step is by handle and follows no link, and what is gone or closed meanwhile counts as nothing.
/// Not counted: a file a program holds open after its name was removed, which no folder lists any more; and what is in a
/// folder a program took the read bit from. Its names could be read only by changing its bits, under a program that may
/// be setting them itself at that moment.
pub fn bytes_in(dir: &Path, at_most: u64) -> u64 {
    let Ok(top) = sys::open_dir_readable(dir) else {
        return 0;
    };
    let (mut bytes, mut left) = (0u64, at_most);
    let mut open: Vec<(OwnedFd, Vec<OsString>)> = Vec::new();
    let names = |dir: &OwnedFd, left: u64| {
        sys::some_names_in(dir, usize::try_from(left).unwrap_or(usize::MAX)).unwrap_or_default()
    };
    let first = names(&top, left);
    open.push((top, first));
    while let Some((here, todo)) = open.last_mut() {
        let Some(name) = todo.pop() else {
            open.pop();
            continue;
        };
        if left == 0 {
            break;
        }
        left -= 1;
        let Ok(Some(meta)) = sys::meta_at(&*here, &name) else {
            continue;
        };
        bytes = bytes.saturating_add(meta.on_disk);
        if meta.kind != Kind::Dir {
            continue;
        }
        let inner = sys::pin_at(&*here, &name).and_then(|pin| sys::open_pinned_dir(&pin));
        if let (Ok(inner), true) = (inner, open.len() < DEEPEST) {
            let inside = names(&inner, left);
            open.push((inner, inside));
        }
    }
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::{symlink, PermissionsExt};

    /// A folder for one test, gone with it.
    struct Place(PathBuf);

    impl Place {
        fn new(tag: &str) -> Place {
            let at =
                std::env::temp_dir().join(format!("fence-scratch-{tag}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&at);
            std::fs::create_dir_all(&at).expect("a folder");
            Place(std::fs::canonicalize(&at).expect("its real path"))
        }
        fn root(&self) -> PathBuf {
            self.0.join("scratch")
        }
        /// The names in the test's folder.
        fn names(&self) -> Vec<String> {
            let mut names: Vec<String> = std::fs::read_dir(&self.0)
                .expect("listed")
                .map(|e| e.expect("an entry").file_name().to_string_lossy().into())
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn bits(path: &Path) -> u32 {
        std::fs::metadata(path).expect("there").mode() & 0o7777
    }

    #[test]
    fn a_scratch_folder_is_new_closed_to_others_and_gone_when_dropped() {
        let place = Place::new("new");
        let one = make(&place.root(), "s").expect("made");
        let two = make(&place.root(), "s").expect("a name that is taken gets a number");
        assert_ne!(one.dir(), two.dir());
        for scratch in [&one, &two] {
            assert_eq!(bits(&scratch.dir()), 0o700);
            for part in [TMP, VAR_TMP] {
                assert_eq!(bits(&scratch.dir().join(part)), 0o1777);
                assert_eq!(
                    std::fs::read_dir(scratch.dir().join(part))
                        .expect("listed")
                        .count(),
                    0
                );
            }
        }
        assert_eq!(bits(&place.root()), 0o700);
        std::fs::write(two.dir().join("tmp/kept"), "x").expect("written");
        let gone = one.dir();
        drop(one);
        assert!(!gone.exists());
        assert!(
            two.dir().join("tmp/kept").exists(),
            "only its own folder goes"
        );
    }

    #[test]
    fn a_root_others_can_reach_or_that_is_a_link_is_refused() {
        let place = Place::new("root");
        std::fs::create_dir(place.root()).expect("a folder");
        std::fs::set_permissions(place.root(), std::fs::Permissions::from_mode(0o755))
            .expect("mode");
        assert!(make(&place.root(), "s").is_err(), "others can list it");
        std::fs::remove_dir(place.root()).expect("removed");
        let elsewhere = place.0.join("elsewhere");
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(&elsewhere)
            .expect("a folder");
        symlink(&elsewhere, place.root()).expect("a link");
        assert!(make(&place.root(), "s").is_err(), "a link is not followed");
        assert_eq!(std::fs::read_dir(&elsewhere).expect("listed").count(), 0);
    }

    /// Fill a scratch folder with what a program could leave to lead a clearing astray, and give the folder outside.
    fn left_by_a_program(place: &Place, scratch: &Path) -> PathBuf {
        let outside = place.0.join("outside");
        std::fs::create_dir_all(outside.join("sub")).expect("folders");
        std::fs::write(outside.join("sub/keep"), "kept").expect("a file");
        let tmp = scratch.join(TMP);
        symlink(&outside, tmp.join("to-folder")).expect("a link");
        symlink(outside.join("sub/keep"), tmp.join("to-file")).expect("a link");
        symlink("../../../outside", scratch.join(VAR_TMP).join("up")).expect("a link");
        std::fs::create_dir_all(tmp.join("closed/in")).expect("folders");
        std::fs::write(tmp.join("closed/in/f"), "x").expect("a file");
        std::fs::set_permissions(tmp.join("closed"), std::fs::Permissions::from_mode(0o000))
            .expect("mode");
        // The program owns its /tmp and can take its bits away.
        std::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o000)).expect("mode");
        outside
    }

    #[test]
    fn a_link_left_in_a_scratch_folder_leads_nowhere_when_it_is_cleared() {
        let place = Place::new("links");
        let scratch = make(&place.root(), "s").expect("made");
        let (dir, outside) = (scratch.dir(), left_by_a_program(&place, &scratch.dir()));
        drop(scratch);
        assert!(!dir.exists(), "all of it goes, closed folders too");
        assert_eq!(
            std::fs::read_to_string(outside.join("sub/keep")).expect("still there"),
            "kept"
        );
    }

    /// A new run's folder with a scratch folder in it, as a run that was killed leaves them, and the folder outside.
    fn left_by_a_killed_run(place: &Place) -> (Root, PathBuf) {
        let root = Root::make(&place.0).expect("made");
        let scratch = make(root.dir(), "s").expect("made");
        let outside = left_by_a_program(place, &scratch.dir());
        // As a kill does: nothing clears it.
        std::mem::forget(scratch);
        (root, outside)
    }

    /// Clear what is left, with `in_use` folders of runs that go on. A program that another test starts at this moment
    /// has a copy of the lock until it is another program (fork, then exec), so it is tried again as a start does.
    fn cleared(place: &Place, in_use: usize) -> Left {
        for _ in 0..100 {
            let left = clear_left(&place.0).expect("looked");
            if left.in_use == in_use {
                return left;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("not {in_use} in use: {:?}", clear_left(&place.0));
    }

    #[test]
    fn what_a_killed_run_left_goes_once_nobody_holds_it() {
        let place = Place::new("leftovers");
        let (root, outside) = left_by_a_killed_run(&place);
        let dir = root.dir().to_path_buf();
        assert_eq!(bits(&dir), 0o700);
        assert!(root.is_there());
        let left = clear_left(&place.0).expect("looked");
        assert_eq!((left.in_use, left.not_ours.len()), (1, 0));
        assert!(left.failed.is_empty(), "{left:?}");
        assert!(
            dir.join("s").join(TMP).exists(),
            "a running Workroom still uses it"
        );
        // The kernel does the same when the process that holds it ends.
        drop(root);
        let new = Root::make(&place.0).expect("a new run's own");
        let left = cleared(&place, 1);
        assert!(left.not_ours.is_empty(), "{left:?}");
        assert!(left.failed.is_empty(), "{left:?}");
        assert!(!dir.exists(), "all of it goes, closed folders too");
        assert!(new.is_there(), "the new run's stays");
        assert_eq!(
            std::fs::read_to_string(outside.join("sub/keep")).expect("still there"),
            "kept"
        );
        std::fs::remove_dir_all(new.dir()).expect("removed");
        assert!(!new.is_there(), "it is seen that it is gone");
    }

    /// A folder of the person's stays, whatever it is called and however closed it is: only the file Workroom writes
    /// into its own says that it is Workroom's.
    #[test]
    fn a_folder_workroom_did_not_make_is_never_deleted() {
        let place = Place::new("theirs");
        let elsewhere = place.0.join("elsewhere");
        std::fs::create_dir(&elsewhere).expect("a folder");
        std::fs::write(elsewhere.join(MARK), MARK_TEXT).expect("a file");
        let theirs = |name: &str| {
            let dir = place.0.join(name);
            std::fs::create_dir(&dir).expect("a folder");
            std::fs::write(dir.join("notes"), "mine").expect("a file");
            std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).expect("mode");
            dir
        };
        // Names that are not looked at, even with the file in them.
        for name in ["scratch", "workroom-scratch-", "workroom-scratch-1a"] {
            std::fs::write(theirs(name).join(MARK), MARK_TEXT).expect("a file");
        }
        // The name of one of Workroom's: with no such file, with other words in it, with a link or a folder there.
        theirs("workroom-scratch-1");
        std::fs::write(theirs("workroom-scratch-2").join(MARK), "mine").expect("a file");
        std::fs::write(
            theirs("workroom-scratch-3").join(MARK),
            format!("{MARK_TEXT}and more"),
        )
        .expect("a file");
        symlink(
            elsewhere.join(MARK),
            theirs("workroom-scratch-4").join(MARK),
        )
        .expect("a link");
        std::fs::create_dir(theirs("workroom-scratch-5").join(MARK)).expect("a folder");
        symlink(&elsewhere, place.0.join("workroom-scratch-6")).expect("a link");
        std::fs::write(place.0.join("workroom-scratch-7"), MARK_TEXT).expect("a file");
        let before = place.names();
        let mut left = clear_left(&place.0).expect("looked");
        left.not_ours.sort();
        let said: Vec<PathBuf> = (1..=7)
            .map(|n| place.0.join(format!("workroom-scratch-{n}")))
            .collect();
        assert_eq!(left.not_ours, said, "each is named");
        assert_eq!(left.in_use, 0);
        assert!(left.failed.is_empty(), "{left:?}");
        assert_eq!(place.names(), before);
        for name in before.iter().filter(|n| place.0.join(n).is_dir()) {
            let notes = place.0.join(name).join("notes");
            assert!(
                name == "elsewhere" || name == "workroom-scratch-6" || notes.exists(),
                "{name}"
            );
        }
        assert!(elsewhere.join(MARK).exists());
    }

    #[test]
    fn a_clearing_that_was_cut_short_is_gone_on_with() {
        let place = Place::new("cut");
        let (root, _) = left_by_a_killed_run(&place);
        let dir = root.dir().to_path_buf();
        drop(root);
        // What cannot be deleted stops it: the file that says whose it is must still be there.
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o500)).expect("mode");
        let left = cleared(&place, 0);
        assert_eq!(left.failed.len(), 1, "{left:?}");
        assert!(dir.join(MARK).exists());
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700)).expect("mode");
        let left = cleared(&place, 0);
        assert!(left.failed.is_empty(), "{left:?}");
        assert!(!dir.exists());
    }

    #[test]
    fn the_size_counts_what_is_there_and_follows_no_link() {
        let place = Place::new("size");
        let scratch = make(&place.root(), "s").expect("made");
        let big = place.0.join("big");
        std::fs::write(&big, vec![1u8; 3 << 20]).expect("a file");
        symlink(&big, scratch.dir().join("tmp/link")).expect("a link");
        symlink(&place.0, scratch.dir().join("tmp/up")).expect("a link");
        assert!(bytes_in(&scratch.dir(), 1000) < 1 << 20);
        std::fs::create_dir(scratch.dir().join("var-tmp/a")).expect("a folder");
        std::fs::write(scratch.dir().join("var-tmp/a/f"), vec![1u8; 2 << 20]).expect("a file");
        std::fs::File::open(scratch.dir().join("var-tmp/a/f"))
            .and_then(|f| f.sync_all())
            .expect("on the disk");
        let size = bytes_in(&scratch.dir(), 1000);
        assert!((2 << 20..3 << 20).contains(&size), "{size}");
        assert_eq!(bytes_in(&place.0.join("missing"), 1000), 0);
    }
}
