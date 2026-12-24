//! A task's copy of its project's ready-made build (`ready.rs`), made in small pieces while the task's agent reads: its
//! first test run then finds it there, or waits only for the rest.
//!
//! **Why not `cp`.** A copy in the background goes at the lowest priority, and an ordinary user's process can never be
//! given a higher one again. So the copying can be handed on: between two pieces everything it needs is in
//! [`Copying::work`], and a run that needs the copy has a thread of ordinary priority go on from there
//! ([`Copying::hurry`]). It also ends with Workroom, however that ends, and with a word ([`Copying::stop`]).
//!
//! **At the lowest priority** ([`at_lowest_priority`]) is not enough where the disk's scheduler knows none. So the thread
//! also rests after each piece for as long as the piece took, and of all the copies that no run waits for only one copies at
//! a time ([`ONE_AT_A_TIME`]). One that a run waits for does not wait for them: it goes on beside them. What is written is
//! sent to the disk piece by piece: a heap of it in memory would hold up everybody else's forced writes later.
//!
//! **One whole build.** Both folders are held open and everything is found through these handles, never by a path again: a
//! new ready-made build that takes the place of the one that is copied changes nothing here. That one's files stay until
//! no copy reads them ([`Copying::reads`]).
//!
//! **Whole, and as it was made.** The kept build has a list of what is in it, with each file's hash ([`contents`]), and the
//! copy is held against that list while it is read. A file that is another one, missing or too many makes the build
//! *damaged* ([`Copying::is_damaged`]): the copy is no use, and the kept build is not used again (`ready.rs`).
//!
//! What is copied is a folder of Workroom's own that nothing writes to: files, folders and links, with their times,
//! permissions and several names, but without extended attributes. Anything else in it is an error, for a copy made ahead
//! and for the one that the task's first run then begins alike: that run says why it has none and builds what it needs
//! itself.
//!
//! Area: Checks.

use std::collections::{HashMap, VecDeque};
use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use sha2::{Digest, Sha256};

use super::lock;

/// How much of a file is read at once.
const READ: usize = 1 << 20;
/// The most bytes and the most files in one piece: what a run waits for at most before its own thread goes on.
const PIECE: u64 = 4 << 20;
const PIECE_FILES: usize = 64;
/// The longest rest between two pieces.
const LONGEST_REST: Duration = Duration::from_secs(2);

/// Held for each piece at the lowest priority and the rest after it. However many tasks begin at once, there are never two
/// pieces side by side: their copies are made one after another. The lock hands nothing on in turn, so the copy that has it
/// mostly takes it again for its next piece, until it is whole. A copy that a run waits for does not take it.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// The path of `rel` below the open folder, whatever that folder is called by now.
fn below(dir: &OwnedFd, rel: &Path) -> PathBuf {
    Path::new("/proc/self/fd")
        .join(dir.as_raw_fd().to_string())
        .join(rel)
}

fn text(e: impl std::fmt::Display) -> String {
    e.to_string()
}

/// The time of a file, a folder or a link itself.
fn set_time(at: &Path, meta: &std::fs::Metadata) -> std::io::Result<()> {
    use rustix::fs::{utimensat, AtFlags, Timespec, Timestamps, CWD};
    let time = Timespec {
        tv_sec: meta.mtime(),
        tv_nsec: meta.mtime_nsec() as _,
    };
    let times = Timestamps {
        last_access: time,
        last_modification: time,
    };
    Ok(utimensat(CWD, at, &times, AtFlags::SYMLINK_NOFOLLOW)?)
}

/// A file that is copied over several pieces.
struct Open {
    from: File,
    to: File,
    rel: PathBuf,
    meta: std::fs::Metadata,
    done: u64,
    /// It has its content already, by shared blocks: it is only read, for its hash.
    shared: bool,
    hash: Sha256,
}

/// What is in a build: each file and link by its path, with its size and the hash of its content, or of where it leads.
pub(super) type Contents = HashMap<PathBuf, (u64, String)>;

fn link_hash(at: &Path) -> std::io::Result<String> {
    Ok(ledger::hex::sha256_hex(
        std::fs::read_link(at)?.as_os_str().as_encoded_bytes(),
    ))
}

/// The list of what is in the folder `top`, for [`read_contents`]. No link is followed.
pub(super) fn contents(top: &Path) -> std::io::Result<Vec<u8>> {
    use std::os::unix::ffi::OsStrExt;
    let top = fence::sys::open_dir_readable(top)?;
    let (mut out, mut left) = (Vec::new(), vec![PathBuf::new()]);
    while let Some(dir) = left.pop() {
        for entry in std::fs::read_dir(below(&top, &dir))? {
            let entry = entry?;
            let (at, rel) = (entry.path(), dir.join(entry.file_name()));
            let (size, hash) = match entry.file_type()? {
                kind if kind.is_dir() => {
                    left.push(rel);
                    continue;
                }
                kind if kind.is_symlink() => (0, link_hash(&at)?),
                kind if kind.is_file() => {
                    let (mut hash, mut size) = (Sha256::new(), 0);
                    let (mut file, mut part) = (File::open(&at)?, vec![0; READ]);
                    loop {
                        match file.read(&mut part)? {
                            0 => break,
                            n => {
                                hash.update(&part[..n]);
                                size += n as u64;
                            }
                        }
                    }
                    (size, ledger::hex::hex(&hash.finalize()))
                }
                _ => continue, // copying it says so
            };
            out.extend_from_slice(format!("{size} {hash} ").as_bytes());
            out.extend_from_slice(rel.as_os_str().as_bytes());
            out.push(0);
        }
    }
    Ok(out)
}

/// The list [`contents`] made; none when it cannot be read.
pub(super) fn read_contents(text: &[u8]) -> Option<Contents> {
    use std::os::unix::ffi::OsStrExt;
    let lines = text
        .strip_suffix(&[0])
        .or(text.is_empty().then_some(text))?;
    let lines = lines.split(|b| *b == 0).filter(|l| !l.is_empty());
    lines
        .map(|line| {
            let mut parts = line.splitn(3, |b| *b == b' ');
            let size = std::str::from_utf8(parts.next()?).ok()?.parse().ok()?;
            let hash = String::from_utf8(parts.next()?.to_vec()).ok()?;
            let path = std::ffi::OsStr::from_bytes(parts.next()?);
            Some((PathBuf::from(path), (size, hash)))
        })
        .collect()
}

fn damaged(rel: &Path, what: &str) -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        format!("{} {what}", rel.display()),
    )
}

/// A copy half way.
pub(super) struct Copier {
    from: OwnedFd,
    to: OwnedFd,
    /// Folders not looked into yet, and files and links not copied yet.
    folders: Vec<PathBuf>,
    files: VecDeque<PathBuf>,
    open: Option<Open>,
    /// Every folder made: they get their times and permissions last, when nothing is put in them any more.
    made: Vec<(PathBuf, std::fs::Metadata)>,
    /// Where the first of a file's several names is.
    names: HashMap<(u64, u64), PathBuf>,
    /// The file system may share blocks between two files, as far as is known.
    shares: bool,
    /// What is to be in the build and was not copied yet; none for a build with no such list.
    expected: Option<Contents>,
    /// The size and hash of each file and link with several names, as [`contents`] has them, for its other names.
    hashes: HashMap<PathBuf, (u64, String)>,
    /// How many bytes were copied so far.
    copied: u64,
    part: Vec<u8>,
}

impl Copier {
    /// The copy of the open folder `from` in `to`, which is made here, with the folders at its top. `expected`: what is to
    /// be in it.
    pub(super) fn new(
        from: OwnedFd,
        to: &Path,
        expected: Option<Contents>,
    ) -> Result<Copier, String> {
        crate::fsutil::private_dir(to)?;
        let mut copier = Copier {
            from,
            to: fence::sys::open_dir_readable(to).map_err(text)?,
            folders: vec![PathBuf::new()],
            files: VecDeque::new(),
            open: None,
            made: Vec::new(),
            names: HashMap::new(),
            shares: true,
            expected,
            hashes: HashMap::new(),
            copied: 0,
            part: vec![0; READ],
        };
        copier.look_in_next().map_err(text)?;
        Ok(copier)
    }

    /// Copy all of it here and now.
    pub(super) fn whole(&mut self) -> Result<(), String> {
        while self.piece().map_err(text)? {}
        Ok(())
    }

    /// The file or link `rel` has this content: is it what is to be there?
    fn hold_against(&mut self, rel: &Path, size: u64, hash: &str) -> std::io::Result<()> {
        let Some(expected) = &mut self.expected else {
            return Ok(());
        };
        match expected.remove(rel) {
            Some((s, h)) if s == size && h == hash => Ok(()),
            Some(_) => Err(damaged(rel, "is not as it was when the build was made")),
            None => Err(damaged(rel, "was not there when the build was made")),
        }
    }

    /// Copy one piece. False when that was the last.
    fn piece(&mut self) -> std::io::Result<bool> {
        let (mut bytes, mut files) = (0, 0);
        while bytes < PIECE && files < PIECE_FILES {
            if let Some(open) = &mut self.open {
                let n = open.from.read(&mut self.part)?;
                if n == 0 {
                    self.close()?;
                    continue;
                }
                open.hash.update(&self.part[..n]);
                if !open.shared {
                    open.to.write_all(&self.part[..n])?;
                    // It begins to write these bytes to the disk now, at this thread's priority, and waits for nothing.
                    let _ = rustix::fs::fadvise(
                        &open.to,
                        open.done,
                        std::num::NonZeroU64::new(n as u64),
                        rustix::fs::Advice::DontNeed,
                    );
                }
                open.done += n as u64;
                bytes += n as u64;
                self.copied += n as u64;
            } else if let Some(rel) = self.files.pop_front() {
                files += 1;
                self.begin(rel)?;
            } else if !self.look_in_next()? {
                if let Some(rel) = self.expected.as_ref().and_then(|e| e.keys().next()) {
                    return Err(damaged(rel, "is missing"));
                }
                // The deepest first, or a folder without write permission would keep out what is below it.
                for (rel, meta) in self.made.iter().rev() {
                    let at = below(&self.to, rel);
                    set_time(&at, meta)?;
                    std::fs::set_permissions(&at, meta.permissions())?;
                }
                return Ok(false);
            }
        }
        Ok(true)
    }

    /// List the next folder, and make the ones in it. False when there is none left.
    fn look_in_next(&mut self) -> std::io::Result<bool> {
        let Some(dir) = self.folders.pop() else {
            return Ok(false);
        };
        for entry in std::fs::read_dir(below(&self.from, &dir))? {
            let entry = entry?;
            let rel = dir.join(entry.file_name());
            if entry.file_type()?.is_dir() {
                std::fs::create_dir(below(&self.to, &rel))?;
                self.made.push((rel.clone(), entry.metadata()?));
                self.folders.push(rel);
            } else {
                self.files.push_back(rel);
            }
        }
        Ok(true)
    }

    /// Begin the next file, or make the link.
    fn begin(&mut self, rel: PathBuf) -> std::io::Result<()> {
        let (from, to) = (below(&self.from, &rel), below(&self.to, &rel));
        let meta = std::fs::symlink_metadata(&from)?;
        if meta.nlink() > 1 {
            // Another name of a file that is in the copy already: never of one in the kept build.
            let first = self.names.entry((meta.dev(), meta.ino()));
            match first {
                std::collections::hash_map::Entry::Occupied(first) => {
                    let first = first.get();
                    std::fs::hard_link(below(&self.to, first), to)?;
                    let (size, hash) = self.hashes.get(first).cloned().unwrap_or_default();
                    return self.hold_against(&rel, size, &hash);
                }
                std::collections::hash_map::Entry::Vacant(none) => {
                    none.insert(rel.clone());
                }
            }
        }
        if meta.is_symlink() {
            std::os::unix::fs::symlink(std::fs::read_link(&from)?, &to)?;
            set_time(&to, &meta)?;
            let hash = link_hash(&from)?;
            self.hold_against(&rel, 0, &hash)?;
            if meta.nlink() > 1 {
                self.hashes.insert(rel, (0, hash));
            }
            return Ok(());
        }
        if !meta.is_file() {
            let what = format!("{} is no file, folder or link", rel.display());
            return Err(std::io::Error::other(what));
        }
        let (from, to) = (
            File::open(&from)?,
            std::fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .open(&to)?,
        );
        let mut shared = false;
        if self.shares && meta.len() > 0 {
            shared = fence::sys::clone_file(&to, &from).is_ok();
            self.shares = shared;
        }
        self.open = Some(Open {
            from,
            to,
            rel,
            meta,
            done: 0,
            shared,
            hash: Sha256::new(),
        });
        Ok(())
    }

    /// The open file is whole.
    fn close(&mut self) -> std::io::Result<()> {
        let Some(open) = self.open.take() else {
            return Ok(());
        };
        if open.done != open.meta.len() {
            let what = format!("{} changed while it was copied", open.rel.display());
            return Err(std::io::Error::other(what));
        }
        open.to
            .set_permissions(PermissionsExt::from_mode(open.meta.mode() & 0o7777))?;
        set_time(&below(&self.to, &open.rel), &open.meta)?;
        let hash = ledger::hex::hex(&open.hash.finalize());
        self.hold_against(&open.rel, open.done, &hash)?;
        if open.meta.nlink() > 1 {
            self.hashes.insert(open.rel, (open.done, hash));
        }
        Ok(())
    }
}

/// Put the calling thread, and no other, at the lowest priority the machine has for the processor and the disk. There is
/// no way back for it.
fn at_lowest_priority() {
    // `PID/task/TID`.
    let me = std::fs::read_link("/proc/thread-self").ok();
    let Some(tid) = me.as_deref().and_then(Path::file_name) else {
        return;
    };
    let quietly = |program: &str, words: &[&str]| {
        let _ = std::process::Command::new(program)
            .args(words)
            .arg(tid)
            .stdin(std::process::Stdio::null())
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    };
    quietly("/usr/bin/ionice", &["-c", "3", "-p"]);
    quietly("/usr/bin/renice", &["-n", "19", "-p"]);
}

/// Where a copy stands.
#[derive(Clone, PartialEq, Debug)]
enum Stands {
    /// Not known yet whether the task gets one.
    Asked,
    Goes,
    Whole,
    /// None was made, or it did not come to its end: why.
    None(String),
}

/// What is copied, and where it was found, once it is known that a task gets its copy.
pub(super) struct Start {
    pub(super) copier: Copier,
    /// The list of the build's files, to be put beside the copy once it is whole.
    pub(super) list: String,
    /// How many bytes it takes, as far as is known.
    pub(super) bytes: u64,
    /// Is there room on the disk to go on? Asked before each piece, with whether a run waits for the copy.
    pub(super) room: Box<dyn Fn(bool) -> bool + Send>,
}

/// The copy that is made for a task before its first run.
pub(super) struct Copying {
    /// Where the copy is, and its list: a name that no other copy had.
    pub(super) folder: PathBuf,
    list_at: PathBuf,
    /// Which folder is copied: its device and number.
    source: Mutex<Option<(u64, u64)>>,
    /// The copying itself, held for one piece at a time; none before it began and after it ended.
    work: Mutex<Option<Start>>,
    /// A run waits for the copy: the thread at the lowest priority leaves the rest to another.
    hurried: AtomicBool,
    stopped: AtomicBool,
    damaged: AtomicBool,
    /// A run waits for it, or for the word whether there is to be one.
    wanted: AtomicBool,
    /// How many bytes it still has to write.
    left: AtomicU64,
    /// How long a run has waited for it, in milliseconds.
    waited: AtomicU64,
    /// It was begun before any run asked for it.
    pub(super) early: bool,
    stands: Mutex<Stands>,
    moved: Condvar,
}

/// A thread that copies ends, however it does: nobody goes on waiting for it. The one at the lowest priority (`.1`) may have
/// left the rest to another.
struct Ends<'a>(&'a Copying, bool);

impl Drop for Ends<'_> {
    fn drop(&mut self) {
        if !(self.1 && self.0.hurried.load(Ordering::SeqCst)) {
            self.0.now(Stands::None("the copying broke off".into()));
        }
    }
}

impl Copying {
    pub(super) fn new(folder: PathBuf, list_at: PathBuf, early: bool) -> Copying {
        Copying {
            folder,
            list_at,
            source: Mutex::new(None),
            work: Mutex::new(None),
            hurried: AtomicBool::new(false),
            stopped: AtomicBool::new(false),
            damaged: AtomicBool::new(false),
            wanted: AtomicBool::new(false),
            left: AtomicU64::new(0),
            waited: AtomicU64::new(0),
            early,
            stands: Mutex::new(Stands::Asked),
            moved: Condvar::new(),
        }
    }

    /// Make the copy in the background. `decide` says whether there is to be one, and `ended` hears how it went, once it
    /// has ended here. Both take locks that others wait for, so they are called at ordinary priority: only the copying
    /// itself is at the lowest, on a thread of its own, as a thread cannot be given its priority back.
    pub(super) fn go(
        self: &Arc<Self>,
        decide: impl FnOnce(&Copying) -> Result<Start, String> + Send + 'static,
        ended: impl FnOnce(bool) + Send + 'static,
    ) {
        let me = Arc::clone(self);
        let named = |name: &str| std::thread::Builder::new().name(name.into());
        let no_thread = || Stands::None("no thread for it could be started".into());
        let started = named("copy-decides").spawn(move || {
            let _waited_for = Ends(&me, true);
            me.begin(decide);
            if me.is_under_way() {
                let low = Arc::clone(&me);
                let copies = named("copy-ahead").spawn(move || {
                    let _waited_for = Ends(&low, true);
                    at_lowest_priority();
                    low.copy(true);
                });
                match copies {
                    Ok(copies) => drop(copies.join()),
                    Err(_) if me.is_taken() => {}
                    Err(_) => me.now(no_thread()),
                }
            }
            if !me.is_taken() {
                ended(me.is_whole());
            }
        });
        if started.is_err() {
            self.now(no_thread());
        }
    }

    /// Whether there is to be a copy, as `decide` says, and what of. Nothing is copied yet.
    pub(super) fn begin(&self, decide: impl FnOnce(&Copying) -> Result<Start, String>) {
        // Held until it is decided: once `is_over` has it after a stop, no folder is made any more.
        let mut work = lock(&self.work);
        if self.stopped.load(Ordering::SeqCst) {
            return;
        }
        match decide(self) {
            Ok(start) => {
                self.left.store(start.bytes, Ordering::SeqCst);
                *work = Some(start);
                self.now(Stands::Goes);
            }
            Err(why) => self.now(Stands::None(why)),
        }
    }

    /// The folder `from`, by its handle, is what is copied.
    pub(super) fn reads_from(&self, from: &OwnedFd) -> std::io::Result<()> {
        let meta = fence::sys::meta_of(from)?;
        *lock(&self.source) = Some((meta.dev, meta.ino));
        Ok(())
    }

    /// Does this copy still read the folder `at`? Then its files are not removed yet.
    pub(super) fn reads(&self, at: &Path) -> bool {
        self.is_under_way() && self.is_of(at)
    }

    /// Neither whole nor given up: it is asked for, or being made.
    pub(super) fn is_under_way(&self) -> bool {
        matches!(*lock(&self.stands), Stands::Asked | Stands::Goes)
    }

    /// It is to take so many bytes of the disk. Said as soon as that is decided: whoever asks next for room counts them.
    pub(super) fn takes(&self, bytes: u64) {
        self.left.store(bytes, Ordering::SeqCst);
    }

    /// How many bytes it still has to write.
    pub(super) fn still_to_write(&self) -> u64 {
        if self.is_under_way() {
            self.left.load(Ordering::SeqCst)
        } else {
            0
        }
    }

    /// A run waits for it from now on, or for the word whether there is to be one.
    pub(super) fn want(&self) {
        self.wanted.store(true, Ordering::SeqCst);
    }

    /// Does a run wait for it right now?
    pub(super) fn is_waited_for(&self) -> bool {
        self.wanted.load(Ordering::SeqCst) && self.is_under_way()
    }

    /// Is it, or was it to be, a copy of the folder `at`?
    pub(super) fn is_of(&self, at: &Path) -> bool {
        std::fs::symlink_metadata(at).is_ok_and(|m| *lock(&self.source) == Some((m.dev(), m.ino())))
    }

    /// It ended because what it was to copy is not what was made once.
    pub(super) fn is_damaged(&self) -> bool {
        self.damaged.load(Ordering::SeqCst)
    }

    pub(super) fn say_damaged(&self) {
        self.damaged.store(true, Ordering::SeqCst);
    }

    /// A run waited so long for it.
    pub(super) fn waited(&self, time: Duration) {
        self.waited.store(time.as_millis() as u64, Ordering::SeqCst);
    }

    pub(super) fn waited_secs(&self) -> f64 {
        self.waited.load(Ordering::SeqCst) as f64 / 1000.0
    }

    pub(super) fn is_whole(&self) -> bool {
        *lock(&self.stands) == Stands::Whole
    }

    /// Does it stand so that a run may count on it? Waits until that is known, which takes no copying.
    pub(super) fn is_there(&self) -> bool {
        let mut stands = lock(&self.stands);
        while *stands == Stands::Asked {
            stands = self.moved.wait(stands).unwrap_or_else(|e| e.into_inner());
        }
        !matches!(*stands, Stands::None(_))
    }

    /// A run needs the copy now: the rest of it is made at ordinary priority.
    pub(super) fn hurry(self: &Arc<Self>) {
        if self.hurried.swap(true, Ordering::SeqCst) || self.is_whole() {
            return;
        }
        // A rest between two pieces ends.
        self.moved.notify_all();
        let me = Arc::clone(self);
        let started = std::thread::Builder::new()
            .name("copy-for-run".into())
            .spawn(move || {
                let _waited_for = Ends(&me, false);
                me.copy(false);
            });
        if started.is_err() {
            self.copy(false);
        }
    }

    /// Has a run asked for it?
    pub(super) fn is_taken(&self) -> bool {
        self.hurried.load(Ordering::SeqCst)
    }

    /// Wait until the copy is whole, or is known never to be: why.
    pub(super) fn wait(&self) -> Result<(), String> {
        let mut stands = lock(&self.stands);
        loop {
            match &*stands {
                Stands::Whole => return Ok(()),
                Stands::None(why) => return Err(why.clone()),
                _ => stands = self.moved.wait(stands).unwrap_or_else(|e| e.into_inner()),
            }
        }
    }

    /// Nobody needs it any more. No piece begins after this; one that is being copied is over once [`Copying::is_over`]
    /// comes back.
    pub(super) fn stop(&self) {
        self.stopped.store(true, Ordering::SeqCst);
        self.now(Stands::None("it was not needed any more".into()));
    }

    /// Wait for the end of the piece that is being copied as it is stopped: nothing writes into the folder then.
    pub(super) fn is_over(&self) {
        *lock(&self.work) = None;
    }

    fn now(&self, next: Stands) {
        let mut stands = lock(&self.stands);
        // What has ended stays so.
        if !matches!(*stands, Stands::Whole | Stands::None(_)) {
            *stands = next;
        }
        drop(stands);
        self.moved.notify_all();
    }

    /// Copy piece after piece until all is there, or until another is to go on (`low`: this is the thread at the lowest
    /// priority).
    fn copy(&self, low: bool) {
        let leaves = || low && self.hurried.load(Ordering::SeqCst);
        loop {
            let mut turn = low.then(|| lock(&ONE_AT_A_TIME));
            let mut work = lock(&self.work);
            if leaves() {
                return;
            }
            let Some(start) = work.as_mut() else {
                return;
            };
            if self.stopped.load(Ordering::SeqCst) {
                *work = None;
                return;
            }
            let began = Instant::now();
            let went = if !(start.room)(!low) {
                Err(super::ready::NO_ROOM.into())
            } else {
                start.copier.piece().map_err(|e| {
                    if e.kind() == std::io::ErrorKind::InvalidData {
                        self.damaged.store(true, Ordering::SeqCst);
                    }
                    text(e)
                })
            };
            self.left.store(
                start.bytes.saturating_sub(start.copier.copied),
                Ordering::SeqCst,
            );
            match went {
                Ok(true) => {}
                Ok(false) => {
                    let written = crate::fsutil::write_atomic(
                        &self.list_at,
                        start.list.as_bytes(),
                        crate::fsutil::WriteOpts::PRIVATE,
                    );
                    *work = None;
                    return self
                        .now(written.map_or_else(|e| Stands::None(text(e)), |_| Stands::Whole));
                }
                Err(why) => {
                    *work = None;
                    return self.now(Stands::None(why));
                }
            }
            drop(work);
            if low {
                self.rest(began.elapsed().min(LONGEST_REST));
                // One that a test holds back holds no other task's.
                drop(turn.take());
                crate::test_hooks::wait(test_hook!("WORKROOM_TEST_SLOW_AHEAD"));
            } else {
                crate::test_hooks::wait(test_hook!("WORKROOM_TEST_SLOW_AHEAD_REST"));
            }
        }
    }

    /// Leave the disk to others for so long, or until a run waits or nobody needs the copy any more.
    fn rest(&self, most: Duration) {
        let _ = self
            .moved
            .wait_timeout_while(lock(&self.stands), most, |stands| {
                *stands == Stands::Goes && !self.hurried.load(Ordering::SeqCst)
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::symlink;

    /// A folder with one of everything a build has: `big` takes more than one piece.
    fn build(top: &Path) {
        std::fs::create_dir_all(top.join("out/deep/shut")).unwrap();
        std::fs::write(top.join("out/big"), vec![7; PIECE as usize * 2 + 5]).unwrap();
        std::fs::write(top.join("out/empty"), "").unwrap();
        std::fs::write(top.join("out/deep/run"), "#!/bin/sh\n").unwrap();
        std::fs::write(top.join("out/deep/shut/in"), "in").unwrap();
        std::fs::hard_link(top.join("out/deep/run"), top.join("out/run too")).unwrap();
        symlink("deep/run", top.join("out/link")).unwrap();
        symlink("/nowhere", top.join("out/broken")).unwrap();
        // As `cp -al` makes them: a link with two names.
        std::fs::hard_link(top.join("out/link"), top.join("out/link too")).unwrap();
        let mode = |name: &str, mode| {
            std::fs::set_permissions(top.join(name), PermissionsExt::from_mode(mode)).unwrap();
        };
        mode("out/deep/run", 0o755);
        mode("out/deep/shut/in", 0o444);
        mode("out/deep/shut", 0o555);
        let old = std::time::SystemTime::UNIX_EPOCH + Duration::new(1_500_000_000, 123_456_789);
        for name in [
            "out/big",
            "out/deep/run",
            "out/deep/shut",
            "out/deep",
            "out",
        ] {
            File::open(top.join(name))
                .unwrap()
                .set_modified(old)
                .unwrap();
        }
    }

    /// What is in the folder: each name with its kind, permissions, time, links and content.
    fn seen(top: &Path) -> Vec<String> {
        let (mut all, mut left) = (Vec::new(), vec![top.to_path_buf()]);
        while let Some(dir) = left.pop() {
            for e in std::fs::read_dir(&dir).unwrap().flatten() {
                let (at, m) = (e.path(), e.metadata().unwrap());
                let what = if m.is_dir() {
                    left.push(at.clone());
                    "folder".to_string()
                } else if m.is_symlink() {
                    std::fs::read_link(&at).unwrap().display().to_string()
                } else {
                    ledger::hex::sha256_hex(std::fs::read(&at).unwrap())
                };
                all.push(format!(
                    "{} {:o} {}.{} {} {what}",
                    at.strip_prefix(top).unwrap().display(),
                    m.mode(),
                    m.mtime(),
                    m.mtime_nsec(),
                    if m.is_dir() { 0 } else { m.nlink() },
                ));
            }
        }
        all.sort();
        all
    }

    fn copier(from: &Path, to: &Path) -> Copier {
        let expected = read_contents(&contents(from).unwrap());
        assert!(expected.is_some());
        Copier::new(fence::sys::open_dir_readable(from).unwrap(), to, expected).unwrap()
    }

    #[test]
    fn a_copy_has_all_of_the_build_and_shares_no_file_with_it() {
        let dir = testdir::TestDir::new("workroom-ahead", "whole");
        let (from, to) = (dir.path().join("from"), dir.path().join("to"));
        build(&from);
        let mut c = copier(&from, &to);
        assert!(
            to.join("out").is_dir(),
            "what is at its top is there at once"
        );
        let mut pieces = 1;
        while c.piece().unwrap() {
            pieces += 1;
        }
        assert!(pieces > 2, "{pieces}");
        assert_eq!(seen(&from), seen(&to));
        let id = |at: PathBuf| std::fs::metadata(at).unwrap().ino();
        assert_ne!(id(from.join("out/run too")), id(to.join("out/run too")));
        assert_eq!(id(to.join("out/deep/run")), id(to.join("out/run too")));
        std::fs::write(to.join("out/deep/run"), "changed").unwrap();
        assert_eq!(
            std::fs::read_to_string(from.join("out/run too")).unwrap(),
            "#!/bin/sh\n"
        );
    }

    #[test]
    fn a_new_build_in_the_place_of_the_one_that_is_copied_is_not_mixed_in() {
        let dir = testdir::TestDir::new("workroom-ahead", "swapped");
        let (from, to) = (dir.path().join("from"), dir.path().join("to"));
        build(&from);
        let before = seen(&from);
        let mut c = copier(&from, &to);
        assert!(c.piece().unwrap());
        std::fs::rename(&from, dir.path().join("old")).unwrap();
        std::fs::create_dir_all(from.join("out/deep")).unwrap();
        for name in ["out/big", "out/empty", "out/deep/run"] {
            std::fs::write(from.join(name), "another build").unwrap();
        }
        while c.piece().unwrap() {}
        assert_eq!(seen(&to), before);
    }

    #[test]
    fn what_is_no_file_folder_or_link_is_not_passed_over() {
        let dir = testdir::TestDir::new("workroom-ahead", "socket");
        let from = dir.path().join("from");
        std::fs::create_dir_all(&from).unwrap();
        let _socket = std::os::unix::net::UnixListener::bind(from.join("s")).unwrap();
        let why = copier(&from, &dir.path().join("to")).piece().unwrap_err();
        assert!(why.to_string().contains("s is no file"), "{why}");
    }

    #[test]
    fn a_build_that_is_not_as_it_was_made_is_said_to_be_damaged() {
        type Harm = fn(&Path);
        let harms: [(&str, Harm); 5] = [
            ("is not as it was", |out| {
                // One byte, with the size and the time as they were.
                let time = std::fs::metadata(out.join("big"))
                    .unwrap()
                    .modified()
                    .unwrap();
                let mut text = std::fs::read(out.join("big")).unwrap();
                text[PIECE as usize + 7] = 8;
                std::fs::write(out.join("big"), text).unwrap();
                let file = File::open(out.join("big")).unwrap();
                file.set_modified(time).unwrap();
            }),
            ("is not as it was", |out| {
                std::fs::write(out.join("big"), "").unwrap();
            }),
            ("is missing", |out| {
                std::fs::remove_file(out.join("empty")).unwrap();
            }),
            ("was not there", |out| {
                std::fs::write(out.join("more"), "").unwrap();
            }),
            ("is not as it was", |out| {
                std::fs::remove_file(out.join("link")).unwrap();
                symlink("empty", out.join("link")).unwrap();
            }),
        ];
        for (i, (says, harm)) in harms.into_iter().enumerate() {
            let dir = testdir::TestDir::new("workroom-ahead", &format!("damaged-{i}"));
            let from = dir.path().join("from");
            build(&from);
            let mut c = copier(&from, &dir.path().join("to"));
            harm(&from.join("out"));
            // It is listed again: what is at the top was looked at before.
            c.folders = vec![PathBuf::from("out")];
            let why = loop {
                match c.piece() {
                    Ok(true) => {}
                    Ok(false) => panic!("{says}: not seen"),
                    Err(e) => break e,
                }
            };
            assert_eq!(why.kind(), std::io::ErrorKind::InvalidData);
            assert!(why.to_string().contains(says), "{why}");
        }
        assert!(read_contents(b"3 abc no end").is_none());
    }

    /// A copy that is asked for and not begun, and what it is to begin with.
    fn asked(dir: &Path, room: impl Fn(bool) -> bool + Send + 'static) -> (Arc<Copying>, Start) {
        let from = dir.join("from");
        build(&from);
        let to = dir.join("to");
        let start = Start {
            copier: copier(&from, &to),
            list: "the list".into(),
            bytes: PIECE * 2 + 17,
            room: Box::new(room),
        };
        (
            Arc::new(Copying::new(to, dir.join("to.files"), true)),
            start,
        )
    }

    #[test]
    fn a_run_goes_on_where_the_slow_copy_was_and_only_then_is_there_a_list() {
        let dir = testdir::TestDir::new("workroom-ahead", "hurry");
        // The slow thread stands still where it asks for room, before its second piece, until the run has begun.
        let (at, waits) = std::sync::mpsc::channel();
        let (go, goes) = std::sync::mpsc::channel::<()>();
        let asked_before = AtomicBool::new(false);
        let (c, start) = asked(dir.path(), move |a_run_waits| {
            if !a_run_waits && asked_before.swap(true, Ordering::SeqCst) {
                at.send(()).unwrap();
                goes.recv().unwrap();
            }
            true
        });
        c.go(move |_| Ok(start), |_| {});
        assert!(c.is_there());
        waits.recv().unwrap();
        assert!(!c.is_whole() && !dir.path().join("to.files").exists());
        c.hurry();
        go.send(()).unwrap();
        c.wait().unwrap();
        assert_eq!(seen(&dir.path().join("from")), seen(&c.folder));
        assert_eq!(
            std::fs::read_to_string(dir.path().join("to.files")).unwrap(),
            "the list"
        );
    }

    #[test]
    fn one_that_is_stopped_or_has_no_room_never_counts_as_whole() {
        for (name, room) in [("stopped", true), ("full", false)] {
            let dir = testdir::TestDir::new("workroom-ahead", name);
            let (c, start) = asked(dir.path(), move |_| room);
            let ended = Arc::new(Mutex::new(None));
            let hears = Arc::clone(&ended);
            let stopped = Arc::clone(&c);
            c.go(
                move |_| {
                    if room {
                        stopped.stop();
                    }
                    Ok(start)
                },
                move |whole| *lock(&hears) = Some(whole),
            );
            assert!(c.wait().is_err());
            while lock(&ended).is_none() {
                std::thread::yield_now();
            }
            assert_eq!(*lock(&ended), Some(false));
            assert!(!c.is_whole() && !dir.path().join("to.files").exists());
        }
    }

    #[test]
    fn a_run_that_waits_goes_on_only_while_the_disk_has_room() {
        let dir = testdir::TestDir::new("workroom-ahead", "filling");
        // Room for the first piece, and none for the next.
        let pieces = AtomicU64::new(0);
        let (c, start) = asked(dir.path(), move |a_run_waits| {
            assert!(a_run_waits);
            pieces.fetch_add(1, Ordering::SeqCst) == 0
        });
        let bytes = start.bytes;
        c.begin(|_| Ok(start));
        assert_eq!(c.still_to_write(), bytes);
        c.copy(false);
        // One piece is written. It is a little more than its size where small files come first: a folder has no order.
        let written = bytes - c.left.load(Ordering::SeqCst);
        assert!((PIECE..PIECE + READ as u64).contains(&written), "{written}");
        assert_eq!(c.still_to_write(), 0, "it has ended");
        assert!(c.wait().unwrap_err().contains("too little room"));
        assert!(!c.is_whole() && !dir.path().join("to.files").exists());
    }

    /// The nice value of the calling thread.
    fn nice() -> i64 {
        let stat = std::fs::read_to_string("/proc/thread-self/stat").unwrap();
        let after = stat.rsplit_once(')').unwrap().1;
        after.split_whitespace().nth(16).unwrap().parse().unwrap()
    }

    #[test]
    fn only_the_copying_is_at_the_lowest_priority_and_not_what_takes_locks() {
        let dir = testdir::TestDir::new("workroom-ahead", "nice");
        let (says, heard) = std::sync::mpsc::channel();
        let (at_room, at_end) = (says.clone(), says.clone());
        let (c, start) = asked(dir.path(), move |_| {
            at_room.send(("copies", nice())).unwrap();
            true
        });
        let decides = move |_: &Copying| {
            says.send(("decides", nice())).unwrap();
            Ok(start)
        };
        c.go(decides, move |_| at_end.send(("ended", nice())).unwrap());
        let own = nice();
        let all: Vec<_> = heard.iter().collect();
        assert_eq!(all.first(), Some(&("decides", own)));
        assert_eq!(all.last(), Some(&("ended", own)));
        assert!(all.contains(&("copies", 19)), "{all:?}");
    }
}
