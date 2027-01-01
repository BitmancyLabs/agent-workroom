//! Writing the record: one entry per line, appended under a lock. The entry is put down in the anchor database as
//! intended, its line is written and flushed to disk, and then its hash is copied to the anchor, which ends the
//! intent. The lock is `flock` on a file beside the record, `<record>.lock`.
//!
//! A stop between those steps (a crash, a kill, the power going) leaves the intent behind, and the next append, which
//! is the `workroom.start` entry when Workroom starts again, finishes it or cuts it (`recover`). Nothing else is
//! ever repaired: damage that is not the cut-short line Workroom was writing itself is left for `verify` to name.

use std::collections::VecDeque;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rustix::fs::{flock, FlockOperation};

use crate::chain::{entry_hash, line, GENESIS};
use crate::json::{self, Map, Value};

/// The entry an append is about to write, put down before its line goes to the file.
#[derive(Debug, Clone, PartialEq)]
pub struct Intent {
    pub seq: u64,
    pub hash: String,
    /// The whole line, without its newline.
    pub line: String,
}

/// The second copy of every entry's hash, kept apart from the file. A
/// tamperer who rewrites an entry and its hash in the file is caught by this copy.
pub trait AnchorCopy {
    /// Record `hash` as entry `seq`'s, and end any intent for that entry or one before it.
    fn put(&mut self, seq: u64, hash: &str) -> Result<(), String>;
    /// The anchored entry with the highest number, if any.
    fn last(&self) -> Result<Option<(u64, String)>, String>;
    /// Put down the one entry being written now, in place of any other.
    fn intend(&mut self, intent: &Intent) -> Result<(), String>;
    /// The entry put down as being written whose hash is not anchored yet, if any.
    fn intended(&self) -> Result<Option<Intent>, String>;
    /// End the intent without anchoring anything: its line never reached the file.
    fn forget_intent(&mut self) -> Result<(), String>;
}

/// Hold a shared lock on `<record>.lock` while reading, so a reader does not see a line whose anchor row is not
/// written yet. None when there is no lock file (nothing was ever appended) or it cannot be opened for reading;
/// the reader then goes on unlocked.
pub fn read_lock(record: &Path) -> Option<File> {
    let mut name = record.file_name()?.to_os_string();
    name.push(".lock");
    let f = File::open(record.with_file_name(name)).ok()?;
    flock(&f, FlockOperation::LockShared).ok()?;
    Some(f)
}

/// The record's lines as bytes, oldest first, one at a time without their line end. `each` ends the reading by
/// giving an error. A record that is not there is an empty one.
fn each_raw(
    record: &Path,
    each: &mut dyn FnMut(&[u8]) -> std::io::Result<()>,
) -> std::io::Result<()> {
    let file = match File::open(record) {
        Ok(f) => f,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    let mut from = BufReader::with_capacity(64 * 1024, file);
    let mut line = Vec::new();
    loop {
        line.clear();
        if from.read_until(b'\n', &mut line)? == 0 {
            return Ok(());
        }
        if line.last() == Some(&b'\n') {
            line.pop();
        }
        each(&line)?;
    }
}

/// The record's lines, oldest first, handed over one at a time without their line end. What a reading holds is one
/// line and a block of the file, however long the record has grown: whatever looks through the record while Workroom
/// runs goes through here, never through a copy of the whole file. A record that is not there is an empty one.
///
/// A record with bytes in it that are not text (UTF-8) is not read: the reading ends in an error at that line, as
/// reading the file whole did, and whoever asked goes by the error and not by the lines before it. Take
/// [`read_lock`] first and keep it for the reading, so no line is seen half written.
pub fn each_line(record: &Path, each: &mut dyn FnMut(&str)) -> std::io::Result<()> {
    each_raw(record, &mut |line| {
        let line = std::str::from_utf8(line).map_err(|_| {
            std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "it holds bytes that are not text (UTF-8)",
            )
        })?;
        each(line);
        Ok(())
    })
}

/// The lines `read` makes something of, oldest first: at most the last `limit` of them, and how many there were in
/// all. `read` gives `None` for a line that is not wanted. Held at once: what the last `limit` came to, and one line.
/// An error means nothing can be said, as for [`each_line`], whose lock this needs too.
pub fn last_matching<T>(
    record: &Path,
    limit: usize,
    read: &mut dyn FnMut(&str) -> Option<T>,
) -> std::io::Result<(usize, Vec<T>)> {
    let mut kept = VecDeque::new();
    let mut all = 0;
    each_line(record, &mut |line| {
        let Some(found) = read(line) else { return };
        all += 1;
        if limit == 0 {
            return;
        }
        if kept.len() == limit {
            kept.pop_front();
        }
        kept.push_back(found);
    })?;
    Ok((all, kept.into()))
}

/// What an entry says, before the record numbers, times and chains it.
pub struct NewEntry<'a> {
    pub org: &'a str,
    pub actor: &'a str,
    pub action: &'a str,
    pub subject: &'a str,
    pub detail: Map,
}

/// An append that failed.
#[derive(Debug, Clone, PartialEq)]
pub struct Failed {
    pub why: String,
    /// The new entry's hash, when its line may be in the record all the same: it was written and could not be taken
    /// back, so the next append may finish it (`recover`). None: the entry is not in the record and will not be.
    pub may_stand: Option<String>,
}

impl From<String> for Failed {
    fn from(why: String) -> Failed {
        Failed {
            why,
            may_stand: None,
        }
    }
}

/// How often an append looks again whether the record's lock is free, when it may only wait until a set time.
const LOOK_AGAIN: Duration = Duration::from_millis(5);

/// The record file.
pub struct Record {
    path: PathBuf,
}

/// A whole-second Unix time.
pub fn now_ts() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// The last line of a file without its newline, and whether the file's last byte is not a newline. Only the end of
/// the file is read, a block at a time from the back, so an append costs the same however long the record is.
/// `None` for an empty file. The same line as splitting the whole file on `\n` and dropping one empty last piece.
pub fn last_line(path: &Path) -> std::io::Result<(Option<Vec<u8>>, bool)> {
    let mut f = File::open(path)?;
    let len = f.metadata()?.len();
    if len == 0 {
        return Ok((None, false));
    }
    let mut last_byte = [0u8; 1];
    f.seek(SeekFrom::Start(len - 1))?;
    f.read_exact(&mut last_byte)?;
    let unterminated = last_byte[0] != b'\n';
    // The line ends before the final newline, if there is one.
    let end = if unterminated { len } else { len - 1 };
    Ok((Some(line_ending_at(&mut f, end)?), unterminated))
}

/// The bytes from just after the last newline before `end` (or the start of the file) up to `end`.
fn line_ending_at(f: &mut File, end: u64) -> std::io::Result<Vec<u8>> {
    let mut tail: Vec<u8> = Vec::new();
    let mut start = end;
    let mut block = 64 * 1024u64;
    loop {
        if let Some(at) = tail.iter().rposition(|b| *b == b'\n') {
            tail.drain(..=at);
            break;
        }
        if start == 0 {
            break;
        }
        let from = start.saturating_sub(block);
        let mut chunk = vec![0u8; (start - from) as usize];
        f.seek(SeekFrom::Start(from))?;
        f.read_exact(&mut chunk)?;
        chunk.extend_from_slice(&tail);
        tail = chunk;
        start = from;
        block = block.saturating_mul(2);
    }
    Ok(tail)
}

/// A field of a line that is a JSON object, if it is a string.
fn field_of(line: &[u8], key: &str) -> Option<String> {
    match json::parse(std::str::from_utf8(line).ok()?) {
        Ok(Value::Object(m)) => m.get(key).and_then(Value::as_str).map(str::to_string),
        _ => None,
    }
}

impl Record {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Record { path: path.into() }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    fn lock_path(&self) -> PathBuf {
        let mut name = self.path.file_name().unwrap_or_default().to_os_string();
        name.push(".lock");
        self.path.with_file_name(name)
    }

    /// Where the next entry continues from: its number, the hash it chains to, and whether the file's last line
    /// lacks its newline. The number is one past the higher of the file's last entry and the anchor copy's last
    /// entry, so entries cut from the end leave a gap that `verify` names, rather than being numbered again and
    /// overwritten in the anchor copy. The hash is the file's last line's, else the anchor copy's, else `genesis`.
    /// Appending never repairs or hides a damaged file; `verify` reports it.
    fn head(&self, anchors: &dyn AnchorCopy) -> Result<(u64, String, bool), String> {
        let (last, unterminated) = match last_line(&self.path) {
            Ok(found) => found,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => (None, false),
            Err(e) => return Err(format!("cannot read {}: {e}", self.path.display())),
        };
        let mut from_file = None;
        if let Some(last) = last {
            let last = String::from_utf8_lossy(&last);
            if let Ok(Value::Object(m)) = json::parse(&last) {
                if let (Some(Value::Int(seq)), Some(Value::Str(hash))) =
                    (m.get("seq"), m.get("hash"))
                {
                    if let Ok(seq) = seq.parse::<u64>() {
                        from_file = Some((seq, hash.clone()));
                    }
                }
            }
        }
        let anchored = anchors.last()?;
        let top = anchored.as_ref().map_or(0, |a| a.0);
        Ok(match (from_file, anchored) {
            (Some((seq, hash)), _) => (seq.max(top), hash, unterminated),
            (None, Some((seq, hash))) => (seq, hash, unterminated),
            (None, None) => (0, GENESIS.to_string(), unterminated),
        })
    }

    /// Append one entry: lock, read where to continue from, write the line, `fsync`, copy the hash to the anchor,
    /// unlock. Any failure is returned and nothing after it is done; a line already written is cut back off the file
    /// and its intent ended. The caller must not go on as if it had been recorded.
    pub fn append(&self, entry: NewEntry<'_>, anchors: &mut dyn AnchorCopy) -> Result<Map, String> {
        self.append_at(entry, now_ts(), anchors)
    }

    /// `append` with the time given (for tests that need fixed entries).
    pub fn append_at(
        &self,
        entry: NewEntry<'_>,
        ts: u64,
        anchors: &mut dyn AnchorCopy,
    ) -> Result<Map, String> {
        self.append_until(entry, ts, None, anchors)
            .map_err(|f| f.why)
    }

    /// `append_at`, waiting for the record's lock until `until` at the latest (None: as long as it takes), and saying
    /// of a failure whether the entry may be in the record all the same.
    pub fn append_until(
        &self,
        entry: NewEntry<'_>,
        ts: u64,
        until: Option<Instant>,
        anchors: &mut dyn AnchorCopy,
    ) -> Result<Map, Failed> {
        let _lock = self.lock_until(until)?;
        self.append_locked(entry, ts, anchors)
    }

    /// Which of `marks` are in the record, each looked for as a piece of a line's text. What a stop cut short is
    /// finished or cut first, as an append does, so the answer holds from here on.
    pub fn holds(
        &self,
        marks: &[String],
        ts: u64,
        until: Option<Instant>,
        anchors: &mut dyn AnchorCopy,
    ) -> Result<Vec<bool>, String> {
        let _lock = self.lock_until(until)?;
        self.repair(ts, anchors).map_err(|f| f.why)?;
        // A line at a time: a mark the program makes has no line end in it, so it is in the record when it is in
        // one of its lines.
        let mut there = vec![false; marks.len()];
        each_raw(&self.path, &mut |line| {
            let line = String::from_utf8_lossy(line);
            for (found, mark) in there.iter_mut().zip(marks) {
                *found = *found || line.contains(mark.as_str());
            }
            Ok(())
        })
        .map_err(|e| format!("cannot read {}: {e}", self.path.display()))?;
        Ok(there)
    }

    /// Take the record's lock, which is let go when the file given back is closed.
    fn lock_until(&self, until: Option<Instant>) -> Result<File, String> {
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir).map_err(|e| format!("cannot make {}: {e}", dir.display()))?;
        }
        let lock = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .mode(0o644)
            .open(self.lock_path())
            .map_err(|e| format!("append failed: lock file: {e}"))?;
        let Some(until) = until else {
            flock(&lock, FlockOperation::LockExclusive)
                .map_err(|e| format!("append failed: lock: {e}"))?;
            return Ok(lock);
        };
        loop {
            match flock(&lock, FlockOperation::NonBlockingLockExclusive) {
                Ok(()) => return Ok(lock),
                Err(rustix::io::Errno::WOULDBLOCK | rustix::io::Errno::INTR)
                    if Instant::now() < until =>
                {
                    std::thread::sleep(LOOK_AGAIN);
                }
                Err(rustix::io::Errno::WOULDBLOCK) => {
                    return Err("append failed: the record is in use by another program".into())
                }
                Err(e) => return Err(format!("append failed: lock: {e}")),
            }
        }
    }

    fn append_locked(
        &self,
        entry: NewEntry<'_>,
        ts: u64,
        anchors: &mut dyn AnchorCopy,
    ) -> Result<Map, Failed> {
        self.repair(ts, anchors)?;
        self.write_entry(entry, ts, anchors)
    }

    /// Finish or cut what a stop cut short (`recover`), and write what was done as an entry of its own.
    fn repair(&self, ts: u64, anchors: &mut dyn AnchorCopy) -> Result<(), Failed> {
        if let Some(detail) = self.recover(anchors)? {
            self.write_entry(
                NewEntry {
                    org: "local",
                    actor: "workroom",
                    action: "record.repair",
                    subject: "record",
                    detail,
                },
                ts,
                anchors,
            )
            // It is not the caller's entry that may stand.
            .map_err(|f| Failed::from(f.why))?;
        }
        Ok(())
    }

    /// Finish or cut the line an append was writing when a stop cut it short. Its intent says which entry it was and
    /// what its line is, and only that is touched:
    /// - the file ends with that whole line, perhaps followed by zero bytes (which some filesystems leave after a
    ///   power loss, where the file grew but its last bytes did not reach the disk): it is anchored, the zero bytes
    ///   are cut and its newline added if that was missing;
    /// - the file ends with a line cut short, whose bytes are the start of that line (perhaps only zero bytes), and
    ///   the line before it is the one the intended entry chains to: those bytes are copied to a file of their own
    ///   beside the record and cut from it;
    /// - the file ends where the anchor copy ends (the line never reached it): the intent is ended.
    ///
    /// In any other case nothing is changed, and `verify` names what it finds. What was done is returned, as the
    /// detail of the `record.repair` entry that the caller writes; None when there was nothing to write.
    pub fn recover(&self, anchors: &mut dyn AnchorCopy) -> Result<Option<Map>, String> {
        let Some(intent) = anchors.intended()? else {
            return Ok(None);
        };
        let (anchored_seq, anchored_hash) = anchors.last()?.unwrap_or((0, GENESIS.to_string()));
        if intent.seq != anchored_seq + 1 {
            return Ok(None);
        }
        let failed = |what: &str, e: std::io::Error| format!("repair failed: {what}: {e}");
        let len = match fs::metadata(&self.path) {
            Ok(m) => m.len(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => 0,
            Err(e) => return Err(failed("cannot read the record", e)),
        };
        let (last, unterminated) = if len == 0 {
            (None, false)
        } else {
            last_line(&self.path).map_err(|e| failed("cannot read the record", e))?
        };
        let mut detail = Map::new();
        detail.insert("entry".into(), Value::Int(intent.seq.to_string()));
        detail.insert("hash".into(), Value::Str(intent.hash.clone()));
        let whole = "the entry was written whole but Workroom stopped before its hash was copied to the anchor; the copy is made now";
        let last = last.unwrap_or_default();
        if last == intent.line.as_bytes() {
            if unterminated {
                self.end_line_at(len)?;
            }
            anchors.put(intent.seq, &intent.hash)?;
            detail.insert("what".into(), Value::Str(whole.into()));
            return Ok(Some(detail));
        }
        if unterminated {
            // Where the last line starts, its bytes before any zero bytes, and the line before it.
            let start = len - last.len() as u64;
            let zeros = last.iter().rev().take_while(|b| **b == 0).count();
            let bytes = &last[..last.len() - zeros];
            let before = if start == 0 {
                None
            } else {
                let mut f =
                    File::open(&self.path).map_err(|e| failed("cannot read the record", e))?;
                Some(
                    line_ending_at(&mut f, start - 1)
                        .map_err(|e| failed("cannot read the record", e))?,
                )
            };
            let zeros_cut = |detail: &mut Map| {
                detail.insert("zero_bytes_cut".into(), Value::Int(zeros.to_string()));
                detail.insert(
                    "what".into(),
                    Value::Str(format!("{whole}; the zero bytes after it were cut")),
                );
            };
            if bytes == intent.line.as_bytes() {
                // The whole line, then zero bytes where its newline should be.
                self.cut_at(start + bytes.len() as u64)?;
                self.end_line_at(start + bytes.len() as u64)?;
                anchors.put(intent.seq, &intent.hash)?;
                zeros_cut(&mut detail);
                return Ok(Some(detail));
            }
            if bytes.is_empty() && before.as_deref() == Some(intent.line.as_bytes()) {
                // The whole line and its newline, then zero bytes.
                self.cut_at(start)?;
                anchors.put(intent.seq, &intent.hash)?;
                zeros_cut(&mut detail);
                return Ok(Some(detail));
            }
            // The line before is the one the intended entry chains to, so the file ended there when the intent was
            // put down, and what follows is the intended line's own start.
            let chained = match (&before, field_of(intent.line.as_bytes(), "prev_hash")) {
                (None, _) => anchored_seq == 0,
                (Some(b), Some(prev)) => field_of(b, "hash").as_deref() == Some(prev.as_str()),
                (Some(_), None) => false,
            };
            if chained && intent.line.as_bytes().starts_with(bytes) {
                return self
                    .cut_torn(&intent, start, &last, detail, anchors)
                    .map(Some);
            }
            return Ok(None);
        }
        // The line never reached the file: the file still ends with the last anchored entry (or is empty).
        let ends_anchored = if last.is_empty() {
            anchored_seq == 0
        } else {
            field_of(&last, "hash").as_deref() == Some(anchored_hash.as_str())
        };
        if ends_anchored {
            anchors.forget_intent()?;
        }
        Ok(None)
    }

    /// Cut the intended line's torn start from the end of the record, keeping its bytes in a file beside it.
    fn cut_torn(
        &self,
        intent: &Intent,
        start: u64,
        last: &[u8],
        mut detail: Map,
        anchors: &mut dyn AnchorCopy,
    ) -> Result<Map, String> {
        let failed = |what: &str, e: std::io::Error| format!("repair failed: {what}: {e}");
        // A file of its own, never one kept before: the same entry number can be cut again (a later tear while the
        // repair itself was being written, or after the anchor copy was put back from a backup).
        let base = format!(
            "{}.cut-{}",
            self.path.file_name().unwrap_or_default().to_string_lossy(),
            intent.seq
        );
        let mut n = 1u32;
        let (kept, mut k) = loop {
            let name = if n == 1 {
                base.clone()
            } else {
                format!("{base}.{n}")
            };
            let kept = self.path.with_file_name(name);
            match OpenOptions::new()
                .create_new(true)
                .write(true)
                .mode(0o600)
                .open(&kept)
            {
                Ok(k) => break (kept, k),
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists && n < 10_000 => n += 1,
                Err(e) => return Err(failed("cannot keep the cut bytes", e)),
            }
        };
        k.write_all(last)
            .and_then(|_| k.sync_all())
            .map_err(|e| failed("cannot keep the cut bytes", e))?;
        self.cut_at(start)?;
        anchors.forget_intent()?;
        detail.insert("cut_bytes".into(), Value::Int(last.len().to_string()));
        detail.insert(
            "cut_sha256".into(),
            Value::Str(crate::hex::sha256_hex(last)),
        );
        detail.insert(
            "kept_in".into(),
            Value::Str(
                kept.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned(),
            ),
        );
        detail.insert(
            "what".into(),
            Value::Str("Workroom stopped while it wrote this entry; the part that reached the file was cut from it and kept beside it, and the entry was not made".into()),
        );
        Ok(detail)
    }

    /// Cut the record to `len` bytes, and flush that to disk.
    fn cut_at(&self, len: u64) -> Result<(), String> {
        OpenOptions::new()
            .write(true)
            .open(&self.path)
            .and_then(|f| f.set_len(len).and_then(|_| f.sync_all()))
            .map_err(|e| format!("repair failed: cannot cut the record: {e}"))
    }

    /// Add the newline a record of `len` bytes ends without.
    fn end_line_at(&self, len: u64) -> Result<(), String> {
        let mut f = OpenOptions::new()
            .write(true)
            .open(&self.path)
            .map_err(|e| format!("repair failed: cannot open the record: {e}"))?;
        f.seek(SeekFrom::Start(len))
            .and_then(|_| f.write_all(b"\n"))
            .and_then(|_| f.sync_all())
            .map_err(|e| format!("repair failed: cannot end the line: {e}"))
    }

    /// Write one entry: intent, line, `fsync`, anchor.
    fn write_entry(
        &self,
        entry: NewEntry<'_>,
        ts: u64,
        anchors: &mut dyn AnchorCopy,
    ) -> Result<Map, Failed> {
        let (seq, prev, unterminated) = self.head(anchors)?;
        // The anchor copy keeps numbers as SQLite integers (i64): refuse before anything is written.
        let seq = seq
            .checked_add(1)
            .filter(|s| i64::try_from(*s).is_ok())
            .ok_or_else(|| "append failed: the entry number is out of range".to_string())?;
        let mut m = Map::new();
        m.insert("seq".into(), Value::Int(seq.to_string()));
        m.insert("ts".into(), Value::Int(ts.to_string()));
        m.insert("org".into(), Value::Str(entry.org.into()));
        m.insert("actor".into(), Value::Str(entry.actor.into()));
        m.insert("action".into(), Value::Str(entry.action.into()));
        m.insert("subject".into(), Value::Str(entry.subject.into()));
        m.insert("detail".into(), Value::Object(entry.detail));
        m.insert("prev_hash".into(), Value::Str(prev));
        let hash = entry_hash(&m)?;
        m.insert("hash".into(), Value::Str(hash.clone()));
        // A last line without its newline (a torn write, a hand edit) stays a line of its own; the new entry is not
        // glued to it.
        let one = line(&m)?;
        anchors
            .intend(&Intent {
                seq,
                hash: hash.clone(),
                line: one.clone(),
            })
            .map_err(|e| format!("append failed: anchor copy: {e}"))?;
        let text = if unterminated { "\n" } else { "" }.to_string() + &one + "\n";
        let mut f: File = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o644)
            .open(&self.path)
            .map_err(|e| format!("append failed: {e}"))?;
        // Where the file ended before this entry: an append that fails from here on cuts the file back to it, so
        // that a line whose action the caller then gives up is not taken in by the next append as made.
        let at = f
            .metadata()
            .map_err(|e| format!("append failed: {e}"))?
            .len();
        let written = f
            .write_all(text.as_bytes())
            .map_err(|e| format!("append failed: {e}"))
            .and_then(|_| {
                f.sync_all()
                    .map_err(|e| format!("append failed: fsync: {e}"))
            })
            .and_then(|_| {
                anchors
                    .put(seq, &hash)
                    .map_err(|e| format!("append failed: anchor copy: {e}"))
            });
        if let Err(e) = written {
            return Err(self.take_back(&f, at, anchors, e, hash));
        }
        Ok(m)
    }

    /// Cut the record back to `at` bytes after a failed append, and end its intent. Returns the append's error, with
    /// what could not be undone added to it. An intent left behind does no harm: its line is gone from the file, so
    /// the next append ends it.
    fn take_back(
        &self,
        f: &File,
        at: u64,
        anchors: &mut dyn AnchorCopy,
        e: String,
        hash: String,
    ) -> Failed {
        if let Err(cut) = f.set_len(at).and_then(|_| f.sync_all()) {
            return Failed {
                why: format!("{e}; the line could not be taken back: {cut}"),
                may_stand: Some(hash),
            };
        }
        Failed::from(match anchors.forget_intent() {
            Ok(()) => e,
            Err(forget) => format!("{e}; its intent could not be ended: {forget}"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The last line as the whole-file reading had it: split on `\n`, drop one empty last piece.
    fn by_whole_file(bytes: &[u8]) -> (Option<Vec<u8>>, bool) {
        let unterminated = !bytes.is_empty() && bytes.last() != Some(&b'\n');
        let mut lines: Vec<&[u8]> = bytes.split(|b| *b == b'\n').collect();
        if lines.last() == Some(&&b""[..]) {
            lines.pop();
        }
        (lines.last().map(|l| l.to_vec()), unterminated)
    }

    #[test]
    fn lines_read_one_at_a_time_are_the_ones_the_whole_file_gives() {
        let dir = std::env::temp_dir().join(format!("ledger-each-line-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("r.ndjson");
        // Longer than the block the file is read in, so a line lies across two of them.
        let long = "x".repeat(200_000);
        let cases: Vec<Vec<u8>> = vec![
            b"".to_vec(),
            b"\n".to_vec(),
            b"a".to_vec(),
            b"a\n".to_vec(),
            b"a\n\nb\n".to_vec(),
            b"a\r\nb".to_vec(),
            format!("{long}\nlast\n{long}").into_bytes(),
            "a\n\u{e9}\u{e9}\n".as_bytes().to_vec(),
        ];
        for bytes in cases {
            fs::write(&path, &bytes).unwrap();
            let text = String::from_utf8(bytes.clone()).unwrap();
            let mut whole: Vec<&str> = text.split('\n').collect();
            if whole.last() == Some(&"") {
                whole.pop();
            }
            let mut read = Vec::new();
            each_line(&path, &mut |l| read.push(l.to_string())).unwrap();
            assert_eq!(read, whole, "{} bytes", bytes.len());
        }
        let _ = fs::remove_file(&path);
        let mut none = 0;
        each_line(&path, &mut |_| none += 1).unwrap();
        assert_eq!(none, 0, "a record that is not there is an empty one");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_last_of_the_wanted_lines_are_kept_and_all_of_them_counted() {
        let dir = std::env::temp_dir().join(format!("ledger-last-of-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("r.ndjson");
        let text: String = (1..=20).map(|n| format!("{n}\n")).collect();
        fs::write(&path, text).unwrap();
        let even = |line: &str| {
            let n: u32 = line.parse().ok()?;
            n.is_multiple_of(2).then_some(n)
        };
        let last = |limit| last_matching(&path, limit, &mut { even }).unwrap();
        assert_eq!(last(3), (10, vec![16, 18, 20]));
        assert_eq!(last(1), (10, vec![20]));
        assert_eq!(last(0), (10, vec![]));
        assert_eq!(last(10).1.len(), 10);
        assert_eq!(
            last(usize::MAX).1,
            (1..=10).map(|n| n * 2).collect::<Vec<_>>()
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_record_with_bytes_that_are_not_text_is_not_read_wherever_they_are() {
        let dir = std::env::temp_dir().join(format!("ledger-not-text-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("r.ndjson");
        // Reading the file whole refused such a record. A reading by lines that passed the line over would go by
        // the lines around it: an acceptance would stand whose withdrawal is the damaged line.
        let cases: [&[u8]; 4] = [
            b"\xff\xfe\nb\n",
            b"a\nb\xff\nc\n",
            b"a\nb\n\xc3",
            b"a\n\xc3\n\xa9\n",
        ];
        for bytes in cases {
            fs::write(&path, bytes).unwrap();
            assert!(
                fs::read_to_string(&path).is_err(),
                "the case is one: {bytes:?}"
            );
            let lines = each_line(&path, &mut |_| {});
            assert_eq!(
                lines.map_err(|e| e.kind()),
                Err(std::io::ErrorKind::InvalidData),
                "{bytes:?}"
            );
            let last = last_matching(&path, 1, &mut |l| Some(l.to_string()));
            assert!(
                last.is_err(),
                "nothing is given of such a record: {bytes:?}"
            );
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn the_last_line_read_from_the_end_is_the_one_the_whole_file_gives() {
        let dir = std::env::temp_dir().join(format!("ledger-last-line-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("r.ndjson");
        let long = "x".repeat(200_000);
        let cases: Vec<Vec<u8>> = vec![
            b"".to_vec(),
            b"\n".to_vec(),
            b"\n\n".to_vec(),
            b"one".to_vec(),
            b"one\n".to_vec(),
            b"one\ntwo".to_vec(),
            b"one\ntwo\n".to_vec(),
            b"one\ntwo\n\n".to_vec(),
            format!("one\n{long}\n").into_bytes(),
            format!("{long}\n{long}").into_bytes(),
            format!("{long}\nshort\n").into_bytes(),
            // A last line exactly one block long, or one byte more: the reading crosses blocks there.
            "x".repeat(64 * 1024).into_bytes(),
            format!("{}\n", "x".repeat(64 * 1024)).into_bytes(),
            format!("one\n{}\n", "x".repeat(64 * 1024 + 1)).into_bytes(),
            "a\n\u{e9}\u{e9}\n".as_bytes().to_vec(),
        ];
        for bytes in cases {
            fs::write(&path, &bytes).unwrap();
            assert_eq!(
                last_line(&path).unwrap(),
                by_whole_file(&bytes),
                "{:?}",
                String::from_utf8_lossy(&bytes[..bytes.len().min(40)])
            );
        }
        fs::remove_dir_all(dir).unwrap();
    }

    /// An anchor copy in memory, whose `put` can be made to fail.
    #[derive(Default)]
    struct Mem {
        rows: std::collections::BTreeMap<u64, String>,
        intent: Option<Intent>,
        fail_put: bool,
    }

    impl AnchorCopy for Mem {
        fn put(&mut self, seq: u64, hash: &str) -> Result<(), String> {
            if self.fail_put {
                return Err("the anchor copy is gone".into());
            }
            self.rows.insert(seq, hash.into());
            if self.intent.as_ref().is_some_and(|i| i.seq <= seq) {
                self.intent = None;
            }
            Ok(())
        }
        fn last(&self) -> Result<Option<(u64, String)>, String> {
            Ok(self.rows.iter().next_back().map(|(s, h)| (*s, h.clone())))
        }
        fn intend(&mut self, intent: &Intent) -> Result<(), String> {
            self.intent = Some(intent.clone());
            Ok(())
        }
        fn intended(&self) -> Result<Option<Intent>, String> {
            Ok(self.intent.clone())
        }
        fn forget_intent(&mut self) -> Result<(), String> {
            self.intent = None;
            Ok(())
        }
    }

    struct Place(PathBuf);

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    impl Place {
        fn new(name: &str) -> Place {
            let dir =
                std::env::temp_dir().join(format!("ledger-record-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Place(dir)
        }
        fn file(&self) -> PathBuf {
            self.0.join("ledger.ndjson")
        }
        fn record(&self) -> Record {
            Record::new(self.file())
        }
    }

    fn entry(action: &str) -> NewEntry<'_> {
        NewEntry {
            org: "local",
            actor: "test",
            action,
            subject: "s",
            detail: Map::new(),
        }
    }

    /// Three entries written, then the database put back as it was while the third was being written.
    fn stopped_while_writing_three(p: &Place) -> (Mem, Intent) {
        let mut a = Mem::default();
        for name in ["one", "two", "three"] {
            p.record().append(entry(name), &mut a).unwrap();
        }
        let text = fs::read_to_string(p.file()).unwrap();
        let line = text.lines().nth(2).unwrap().to_string();
        let hash = a.rows.remove(&3).unwrap();
        let i = Intent { seq: 3, hash, line };
        a.intent = Some(i.clone());
        (a, i)
    }

    fn actions(path: &Path) -> Vec<String> {
        fs::read_to_string(path)
            .unwrap()
            .lines()
            .map(|l| match json::parse(l).unwrap() {
                Value::Object(m) => m.get("action").and_then(Value::as_str).unwrap().to_string(),
                _ => unreachable!(),
            })
            .collect()
    }

    fn check(p: &Place, a: &Mem) -> crate::report::Report {
        let rows = a.rows.iter().map(|(s, h)| (*s as i64, h.clone())).collect();
        crate::report::verify(&p.file(), Some(&rows)).unwrap()
    }

    #[test]
    fn the_marks_a_record_holds_are_found_line_by_line_as_in_the_whole_file() {
        let p = Place::new("holds-by-line");
        let mut a = Mem::default();
        let marks: Vec<String> = [
            "\"action\":\"two\"",
            "\"action\":\"four\"",
            "\"seq\":3,",
            "\"action\":\"one\"",
            "no such piece",
        ]
        .map(String::from)
        .to_vec();
        let none = p.record().holds(&marks, 1, None, &mut a).unwrap();
        assert_eq!(
            none,
            vec![false; 5],
            "a record that is not there holds nothing"
        );
        for name in ["one", "two", "three"] {
            p.record().append(entry(name), &mut a).unwrap();
        }
        let whole = fs::read_to_string(p.file()).unwrap();
        let by_whole: Vec<bool> = marks.iter().map(|m| whole.contains(m.as_str())).collect();
        assert_eq!(by_whole, [true, false, true, true, false], "{whole}");
        assert_eq!(p.record().holds(&marks, 1, None, &mut a).unwrap(), by_whole);
        // Bytes that are no text in one line do not hide a mark in another: this look never refused them.
        let mut bytes = fs::read(p.file()).unwrap();
        bytes.extend_from_slice(b"\xff\xfe \"action\":\"four\"\n");
        fs::write(p.file(), &bytes).unwrap();
        assert_eq!(
            p.record().holds(&marks, 1, None, &mut a).unwrap(),
            [true, true, true, true, false]
        );
    }

    #[test]
    fn zero_bytes_after_the_whole_intended_line_are_cut_and_the_line_is_anchored() {
        // A power loss can leave the file longer than what reached the disk: the whole line and its newline, then
        // zero bytes. The line is the one intended, so it is anchored; only the zeros are cut.
        for newline in [true, false] {
            let p = Place::new(&format!("zeros-after-whole-{newline}"));
            let (mut a, _) = stopped_while_writing_three(&p);
            let mut bytes = fs::read(p.file()).unwrap();
            if !newline {
                bytes.pop();
            }
            bytes.extend_from_slice(&[0u8; 300]);
            fs::write(p.file(), &bytes).unwrap();
            p.record().append(entry("four"), &mut a).unwrap();
            let r = check(&p, &a);
            assert!(r.ok, "{:?}", r.problems);
            assert_eq!(
                actions(&p.file()),
                ["one", "two", "three", "record.repair", "four"]
            );
            assert_eq!(a.intent, None);
            assert!(!p.0.join("ledger.ndjson.cut-3").exists());
        }
    }

    #[test]
    fn zero_bytes_where_the_intended_line_would_have_gone_are_cut() {
        let p = Place::new("zeros-only");
        let (mut a, i) = stopped_while_writing_three(&p);
        let bytes = fs::read(p.file()).unwrap();
        let mut cut = bytes[..bytes.len() - i.line.len() - 1].to_vec();
        cut.extend_from_slice(&[0u8; 100]);
        fs::write(p.file(), &cut).unwrap();
        p.record().append(entry("four"), &mut a).unwrap();
        let r = check(&p, &a);
        assert!(r.ok, "{:?}", r.problems);
        assert_eq!(actions(&p.file()), ["one", "two", "record.repair", "four"]);
        assert_eq!(
            fs::read(p.0.join("ledger.ndjson.cut-3")).unwrap(),
            vec![0u8; 100]
        );
    }

    #[test]
    fn a_torn_start_after_a_line_the_entry_does_not_chain_to_is_left() {
        // The cut-short bytes are the start of the intended line, but the line before them is not the one it chains
        // to: the file did not end there when the intent was put down, so the bytes are not taken as Workroom's.
        let p = Place::new("torn-after-other");
        let (mut a, i) = stopped_while_writing_three(&p);
        let text = fs::read_to_string(p.file()).unwrap();
        let two: String = text.lines().take(2).map(|l| format!("{l}\n")).collect();
        let bytes = format!("{two}{{\"added\":1}}\n{}", &i.line[..i.line.len() / 2]);
        fs::write(p.file(), &bytes).unwrap();
        p.record().append(entry("four"), &mut a).unwrap();
        assert!(fs::read_to_string(p.file()).unwrap().starts_with(&bytes));
        assert!(!actions_raw(&p.file()).contains("record.repair"));
        assert!(!p.0.join("ledger.ndjson.cut-3").exists());
    }

    #[test]
    fn zero_bytes_after_a_line_that_is_neither_intended_nor_chained_to_are_left() {
        // The line before the zeros is not the intended one and not the one it chains to: nothing is Workroom's to
        // repair, so nothing is cut and no repair is written.
        let p = Place::new("zeros-after-other");
        let (mut a, _) = stopped_while_writing_three(&p);
        let text = fs::read_to_string(p.file()).unwrap();
        let two: String = text.lines().take(2).map(|l| format!("{l}\n")).collect();
        let mut bytes = format!("{two}{{\"someone\":\"else\"}}\n").into_bytes();
        bytes.extend_from_slice(&[0u8; 50]);
        fs::write(p.file(), &bytes).unwrap();
        p.record().append(entry("four"), &mut a).unwrap();
        assert!(!actions_raw(&p.file()).contains("record.repair"));
        assert!(fs::read(p.file()).unwrap().starts_with(&bytes));
        assert!(!p.0.join("ledger.ndjson.cut-3").exists());
    }

    fn actions_raw(path: &Path) -> String {
        String::from_utf8_lossy(&fs::read(path).unwrap()).into_owned()
    }

    #[test]
    fn an_append_that_fails_after_its_line_is_written_takes_the_line_back() {
        // The anchor copy refuses the hash: the append fails and the caller does not go on, so the line must not
        // stay for the next append to take in as an entry that was made.
        for unterminated in [false, true] {
            let p = Place::new(&format!("put-fails-{unterminated}"));
            let mut a = Mem::default();
            for name in ["one", "two"] {
                p.record().append(entry(name), &mut a).unwrap();
            }
            if unterminated {
                let mut b = fs::read(p.file()).unwrap();
                b.pop();
                fs::write(p.file(), &b).unwrap();
            }
            let before = fs::read(p.file()).unwrap();
            a.fail_put = true;
            assert!(p.record().append(entry("aborted"), &mut a).is_err());
            assert_eq!(fs::read(p.file()).unwrap(), before);
            assert_eq!(a.intent, None);
            a.fail_put = false;
            p.record().append(entry("four"), &mut a).unwrap();
            let text = actions_raw(&p.file());
            assert!(!text.contains("aborted"), "{text}");
            assert!(!text.contains("record.repair"), "{text}");
            if !unterminated {
                assert!(check(&p, &a).ok);
            }
        }
    }

    #[test]
    fn a_second_cut_of_the_same_entry_number_keeps_the_first() {
        let p = Place::new("cut-twice");
        let (mut a, i) = stopped_while_writing_three(&p);
        fs::write(p.0.join("ledger.ndjson.cut-3"), b"kept earlier").unwrap();
        let bytes = fs::read(p.file()).unwrap();
        let torn = &i.line.as_bytes()[..i.line.len() / 2];
        let mut cut = bytes[..bytes.len() - i.line.len() - 1].to_vec();
        cut.extend_from_slice(torn);
        fs::write(p.file(), &cut).unwrap();
        p.record().append(entry("four"), &mut a).unwrap();
        assert_eq!(
            fs::read(p.0.join("ledger.ndjson.cut-3")).unwrap(),
            b"kept earlier"
        );
        assert_eq!(fs::read(p.0.join("ledger.ndjson.cut-3.2")).unwrap(), torn);
        assert!(actions_raw(&p.file()).contains("\"kept_in\":\"ledger.ndjson.cut-3.2\""));
    }

    #[test]
    fn a_record_that_is_not_there_has_no_last_line() {
        let gone = std::env::temp_dir().join("ledger-last-line-no-such-file");
        assert_eq!(
            last_line(&gone).unwrap_err().kind(),
            std::io::ErrorKind::NotFound
        );
    }

    #[test]
    fn a_missing_record_is_forgotten_but_an_unreadable_one_keeps_its_intent() {
        use std::os::unix::fs::symlink;
        // A link that points to itself cannot be opened, for everyone, root included.
        let p = Place::new("unreadable-link");
        symlink(p.file(), p.file()).unwrap();
        let mut a = Mem {
            intent: Some(Intent {
                seq: 1,
                hash: "ab".repeat(32),
                line: r#"{"seq":1}"#.into(),
            }),
            ..Default::default()
        };
        let e = p.record().recover(&mut a).unwrap_err();
        assert!(
            e.starts_with("repair failed: cannot read the record"),
            "{e}"
        );
        assert!(a.intent.is_some(), "the intent is kept for another try");
        // The record not there at all is another answer: nothing to repair, and the intent is ended.
        fs::remove_file(p.file()).unwrap();
        assert_eq!(p.record().recover(&mut a), Ok(None));
        assert_eq!(a.intent, None);
    }

    #[test]
    fn an_unreadable_record_is_an_error_wherever_it_is_read() {
        use std::os::unix::fs::symlink;
        // A link that points to itself: a record that is there and cannot be read is an error, never an empty
        // one.
        let p = Place::new("each-unreadable");
        symlink(p.file(), p.file()).unwrap();
        assert!(each_line(&p.file(), &mut |_| {}).is_err());
        // Where the entry continues from (head): the error says the record could not be read, and nothing is
        // anchored.
        let r = Place::new("head-unreadable");
        symlink(r.file(), r.file()).unwrap();
        let mut a = Mem::default();
        let e = r.record().append(entry("one"), &mut a).unwrap_err();
        assert!(e.contains("cannot read"), "{e}");
        assert_eq!(a.rows.len(), 0);
        assert_eq!(a.intent, None);
    }

    fn held(p: &Place) -> File {
        let lock = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(p.0.join("ledger.ndjson.lock"))
            .unwrap();
        flock(&lock, FlockOperation::LockExclusive).unwrap();
        lock
    }

    #[test]
    fn an_append_waits_for_the_record_to_be_free_and_refuses_when_it_stays_taken() {
        let p = Place::new("lock-wait");
        let lock = held(&p);
        let given = Duration::from_millis(60);
        let started = Instant::now();
        let e = p
            .record()
            .append_until(
                entry("one"),
                1000,
                Some(Instant::now() + given),
                &mut Mem::default(),
            )
            .unwrap_err();
        assert!(
            e.why.contains("the record is in use by another program"),
            "{}",
            e.why
        );
        assert!(
            started.elapsed() >= given,
            "refused before the time given: {:?}",
            started.elapsed()
        );
        // Let go: the next append takes the lock.
        flock(&lock, FlockOperation::Unlock).unwrap();
        let mut a = Mem::default();
        p.record().append(entry("two"), &mut a).unwrap();
        assert_eq!(actions(&p.file()), ["two"]);
    }

    #[test]
    fn an_append_that_is_waiting_takes_the_lock_when_it_is_let_go_in_between() {
        let p = Place::new("lock-let-go");
        let lock = held(&p);
        let file = p.file();
        let (tx, rx) = std::sync::mpsc::channel();
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let started = Instant::now();
            // Say so before going on, so the wait below begins once the thread is at its place, not before.
            ready_tx.send(()).unwrap();
            let r = Record::new(file)
                .append_until(
                    entry("one"),
                    1000,
                    Some(Instant::now() + Duration::from_secs(30)),
                    &mut Mem::default(),
                )
                .map(|_| started.elapsed());
            tx.send(r).unwrap();
        });
        ready_rx.recv().unwrap();
        // Let go while the append is waiting: it goes on with its entry.
        std::thread::sleep(Duration::from_millis(60));
        flock(&lock, FlockOperation::Unlock).unwrap();
        let r = rx.recv_timeout(Duration::from_secs(10)).unwrap();
        let waited = r.unwrap();
        assert!(
            waited >= Duration::from_millis(30),
            "it never waited: {waited:?}"
        );
    }

    #[test]
    fn a_reader_waits_while_the_record_is_held() {
        let p = Place::new("read-lock-waits");
        let lock = held(&p);
        let file = p.file();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || tx.send(read_lock(&file)).unwrap());
        // What must not happen: the reader is given the record while another holds the lock for writing.
        assert!(
            rx.recv_timeout(Duration::from_millis(150)).is_err(),
            "the reader went on while the record was held"
        );
        flock(&lock, FlockOperation::Unlock).unwrap();
        assert!(rx.recv_timeout(Duration::from_secs(10)).unwrap().is_some());
    }

    #[test]
    fn a_cut_piece_that_cannot_be_made_stops_the_repair_whole() {
        // The record's name is long enough that the file to keep the cut bytes in cannot be named: the lock
        // file's ".lock" still fits in 255 bytes, but the cut file's name does not. That is an error other than
        // "is there already". It holds for root too, who may write in any folder, where a read-only folder
        // would not stop it.
        let dir = std::env::temp_dir().join(format!("ledger-cut-long-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        // 250 bytes: ".lock" makes 255, which fits; ".cut-1" makes 256, which does not.
        let record = dir.join(format!("{}.ndjson", "r".repeat(243)));
        let line = r#"{"seq":1,"hash":"x"}"#;
        let torn = &line.as_bytes()[..7];
        fs::write(&record, torn).unwrap();
        let mut a = Mem {
            intent: Some(Intent {
                seq: 1,
                hash: "x".repeat(64),
                line: line.into(),
            }),
            ..Default::default()
        };
        let e = Record::new(&record).recover(&mut a).unwrap_err();
        assert!(e.contains("cannot keep the cut bytes"), "{e}");
        assert!(a.intent.is_some(), "the intent is not ended");
        assert_eq!(fs::read(&record).unwrap(), torn, "the record is not cut");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_whole_intended_line_left_without_its_newline_is_finished_by_recovering() {
        // The whole line reached the file but its newline did not, and the same with zero bytes after.
        // Recovering anchors the entry and finishes the line, so the file is byte for byte what it was with
        // the newline. This is the one that notices `end_line_at` doing nothing: an append would hide it,
        // because the next entry's line is made to fit a record that ends without a newline.
        for zeros in [0usize, 300] {
            let p = Place::new(&format!("end-line-{zeros}"));
            let (mut a, i) = stopped_while_writing_three(&p);
            let terminated = fs::read(p.file()).unwrap();
            // The file as the stop left it: the whole line without its newline, perhaps with zero bytes after.
            let mut left = terminated[..terminated.len() - 1].to_vec();
            left.extend_from_slice(&vec![0u8; zeros]);
            fs::write(p.file(), &left).unwrap();
            let d = p.record().recover(&mut a).unwrap().unwrap();
            assert_eq!(d.get("entry"), Some(&Value::Int("3".into())));
            assert_eq!(
                a.rows.get(&3),
                Some(&i.hash),
                "the intent's hash is anchored"
            );
            assert_eq!(a.intent, None, "the intent is ended");
            assert_eq!(
                fs::read(p.file()).unwrap(),
                terminated,
                "the line is finished"
            );
        }
    }

    #[test]
    fn a_first_entry_torn_at_the_start_is_cut_and_kept() {
        // The very first entry was being written when Workroom stopped: the file holds the start of its line and
        // nothing before it, so there is no line for it to chain to. Entry 1 chains to the beginning, so the torn
        // start is cut from the record and kept beside it, and the entry is not made.
        let seed = Place::new("first-seed");
        let mut sa = Mem::default();
        seed.record().append(entry("one"), &mut sa).unwrap();
        let line = fs::read_to_string(seed.file())
            .unwrap()
            .lines()
            .next()
            .unwrap()
            .to_string();
        let hash = sa.rows.get(&1).unwrap().clone();
        let p = Place::new("first-torn");
        let mut a = Mem {
            intent: Some(Intent {
                seq: 1,
                hash,
                line: line.clone(),
            }),
            ..Default::default()
        };
        let torn = &line.as_bytes()[..line.len() / 2];
        fs::write(p.file(), torn).unwrap();
        let d = p.record().recover(&mut a).unwrap().unwrap();
        assert_eq!(d.get("entry"), Some(&Value::Int("1".into())));
        assert_eq!(a.intent, None, "the intent is ended");
        assert_eq!(fs::read(p.0.join("ledger.ndjson.cut-1")).unwrap(), torn);
        assert_eq!(
            fs::read(p.file()).unwrap(),
            b"",
            "the torn start is cut from the record"
        );
        // The record is empty again, and the next entry is number 1.
        p.record().append(entry("two"), &mut a).unwrap();
        assert_eq!(actions(&p.file()), ["two"]);
        assert!(check(&p, &a).ok);
    }
}
