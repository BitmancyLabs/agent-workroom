//! The report of `workroom record verify`. The file is read with no trust in it, and every line that does not fit is
//! named, each kind of damage in its own words.

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader};
use std::path::Path;

use crate::chain::{self, entry_hash, GENESIS};
use crate::json::{self, Value};
use crate::waiting::Found;
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, PartialEq)]
pub struct Problem {
    pub line: usize,
    /// The entry number the line claims, if it claims one.
    pub seq: Option<i64>,
    pub problem: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub ok: bool,
    pub file: String,
    pub entries: usize,
    pub anchored: usize,
    /// Whether the entries were compared with an anchor copy at all (none when there is no database).
    pub anchor_copy: bool,
    pub head: String,
    pub problems: Vec<Problem>,
}

/// The first 12 characters and an ellipsis for a string; anything else as it is.
fn short(h: Option<&Value>) -> String {
    match h {
        Some(Value::Str(s)) => s.chars().take(12).collect::<String>() + "…",
        None => "undefined".into(),
        Some(Value::Null) => "null".into(),
        Some(v) => json::canonical(v).unwrap_or_default(),
    }
}

fn short_str(s: &str) -> String {
    short(Some(&Value::Str(s.to_string())))
}

/// An entry number: an integer, or a double with no fraction.
fn seq_of(v: Option<&Value>) -> Option<i64> {
    match v {
        Some(Value::Int(d)) => d.parse().ok(),
        Some(Value::Float(x)) if x.fract() == 0.0 && x.abs() < 9e15 => Some(*x as i64),
        _ => None,
    }
}

fn show_seq(s: Option<i64>) -> String {
    s.map_or("null".into(), |n| n.to_string())
}

/// The anchor copy, as a check reads it: every anchored entry, in the order of the entries' numbers, each handed to
/// `each` as its number and its hash. A check that goes on from an earlier one keeps only the entries after that one,
/// so a reader that hands them over one by one (a database's rows) need never hold them all.
pub trait AnchorRows {
    fn each(&self, each: &mut dyn FnMut(i64, &str)) -> Result<(), String>;
}

impl AnchorRows for BTreeMap<i64, String> {
    fn each(&self, each: &mut dyn FnMut(i64, &str)) -> Result<(), String> {
        for (seq, hash) in self {
            each(*seq, hash);
        }
        Ok(())
    }
}

/// Check the record file against itself (the chain) and against the anchor copy, when there is one. A missing file
/// is an empty record; a file that cannot be read is an error, never an empty record. Bytes that are not UTF-8 are
/// read as U+FFFD, so the line that holds them fails its hash and is named.
pub fn verify(file: &Path, anchors: Option<&BTreeMap<i64, String>>) -> Result<Report, String> {
    verify_since(file, anchors.map(|a| a as &dyn AnchorRows), None).map(|s| s.report)
}

/// What a check that found the record intact keeps, so that the next check need not work every entry out again: how
/// long the file was, a SHA-256 of those bytes, and of the anchor copy's entries up to there, and where the chain
/// stood.
#[derive(Clone)]
pub struct Checked {
    len: u64,
    bytes: [u8; 32],
    entries: usize,
    head: String,
    anchors: Option<[u8; 32]>,
}

impl Checked {
    /// How many entries the record had when it was found intact.
    pub fn entries(&self) -> usize {
        self.entries
    }
}

/// A check, and what the next one can go on from.
pub struct Since {
    pub report: Report,
    /// Kept only when the record was intact and ended with a whole line.
    pub checked: Option<Checked>,
    /// Whether every entry was worked out again (`false`: only those added after `since`).
    pub whole: bool,
}

fn finish(h: &Sha256) -> [u8; 32] {
    h.clone().finalize().into()
}

/// One entry of the anchor copy, fed to a hasher as its number, the length of its hash and its hash: no two lists of
/// entries give the same bytes, whatever text an altered row holds.
fn feed_anchor(h: &mut Sha256, seq: i64, hash: &str) {
    h.update(seq.to_le_bytes());
    h.update((hash.len() as u64).to_le_bytes());
    h.update(hash.as_bytes());
}

/// The anchor copy's entries from `from` to `to`, fed to a hasher in order.
fn feed_anchors(h: &mut Sha256, anchors: &BTreeMap<i64, String>, from: i64, to: i64) {
    if from > to {
        return;
    }
    for (seq, hash) in anchors.range(from..=to) {
        feed_anchor(h, *seq, hash);
    }
}

/// How much of the file is read at a time. The file is never held whole: a record grows for as long as Workroom is
/// used, and it is checked often.
const PIECE: usize = 64 * 1024;

/// The record file, to be read piece by piece; a missing file reads as an empty one.
fn open(file: &Path) -> Result<Box<dyn BufRead>, String> {
    match std::fs::File::open(file) {
        Ok(f) => Ok(Box::new(BufReader::with_capacity(PIECE, f))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Box::new(std::io::empty())),
        Err(e) => Err(cannot_read(file, &e)),
    }
}

fn cannot_read(file: &Path, e: &std::io::Error) -> String {
    format!("cannot read the record file {}: {e}", file.display())
}

/// The anchor copy as a check holds it: the entries it may have to look up, how many there are in all, and the
/// highest number among them.
#[derive(Default)]
struct Anchors {
    held: BTreeMap<i64, String>,
    count: usize,
    max: i64,
}

/// [`verify`], going on from an earlier check that found the record intact. That check's work stands for the
/// bytes it read only if they are all still there, byte for byte (a SHA-256 of them, read again), and the anchor
/// copy still holds the same entries up to there: then only the lines after them are worked out, from where the
/// chain stood. Anything else (a byte changed, the file shorter, an anchor changed or added below, a new line that
/// claims an earlier entry's number) and every entry is worked out again, so the report is the one `verify` gives,
/// in every case the anchor table Workroom makes allows (one row for a number). Either way the file is read piece by
/// piece and line by line, and a check that goes on holds only the anchors after the earlier one: the memory it
/// needs does not grow with the record. Its time still does (every earlier byte and anchor is read again), and a
/// check of every entry holds every anchor.
pub fn verify_since(
    file: &Path,
    anchors: Option<&dyn AnchorRows>,
    since: Option<&Checked>,
) -> Result<Since, String> {
    if let Some(c) = since {
        if let Some(went_on) = go_on(file, anchors, c)? {
            return Ok(went_on);
        }
    }
    let held = match anchors {
        Some(rows) => {
            let mut a = Anchors::default();
            rows.each(&mut |seq, hash| {
                a.count += 1;
                a.max = a.max.max(seq);
                a.held.insert(seq, hash.to_string());
            })?;
            Some(a)
        }
        None => None,
    };
    let mut r = open(file)?;
    let mut chain = Chain::new(0, GENESIS.to_string(), held.as_ref().map(|a| &a.held));
    let read = chain
        .lines(&mut r, Sha256::new(), None)
        .map_err(|e| cannot_read(file, &e))?;
    let anchors_hash = held.as_ref().map(|_| Sha256::new());
    Ok(ends(
        file,
        chain,
        read,
        held.as_ref(),
        anchors_hash,
        0,
        true,
    ))
}

/// The check that goes on from `c`, or None when that check's work does not stand and every entry is to be worked out.
fn go_on(
    file: &Path,
    anchors: Option<&dyn AnchorRows>,
    c: &Checked,
) -> Result<Option<Since>, String> {
    if c.anchors.is_some() != anchors.is_some() {
        return Ok(None);
    }
    let mut r = open(file)?;
    // The bytes the earlier check read, read again.
    let mut bytes_hash = Sha256::new();
    let mut left = c.len;
    while left > 0 {
        let piece = r.fill_buf().map_err(|e| cannot_read(file, &e))?;
        if piece.is_empty() {
            return Ok(None);
        }
        let n = piece.len().min(usize::try_from(left).unwrap_or(usize::MAX));
        bytes_hash.update(&piece[..n]);
        r.consume(n);
        left -= n as u64;
    }
    if finish(&bytes_hash) != c.bytes {
        return Ok(None);
    }
    // The anchors up to there, read again; the ones after them are kept, for the new lines.
    let earlier = c.entries as i64;
    let mut held = None;
    let mut anchors_hash = None;
    if let Some(rows) = anchors {
        let mut a = Anchors::default();
        let mut h = Sha256::new();
        rows.each(&mut |seq, hash| {
            a.count += 1;
            a.max = a.max.max(seq);
            if seq > earlier {
                a.held.insert(seq, hash.to_string());
            } else if seq >= 1 {
                feed_anchor(&mut h, seq, hash);
            }
        })?;
        if Some(finish(&h)) != c.anchors {
            return Ok(None);
        }
        held = Some(a);
        anchors_hash = Some(h);
    }
    let mut chain = Chain::new(c.entries, c.head.clone(), held.as_ref().map(|a| &a.held));
    // A new line that claims an earlier number is compared with an anchor that is not held here.
    let mut read = chain
        .lines(&mut r, bytes_hash, held.as_ref().map(|_| earlier))
        .map_err(|e| cannot_read(file, &e))?;
    if read.refused {
        return Ok(None);
    }
    read.len += c.len;
    Ok(Some(ends(
        file,
        chain,
        read,
        held.as_ref(),
        anchors_hash,
        c.entries,
        false,
    )))
}

/// What reading the lines gave, beside the chain: how many bytes they were, a SHA-256 of all the file's bytes read
/// so far, whether the last of them ended its line, and whether the reading stopped at a line it was not to work out.
struct Read {
    len: u64,
    bytes_hash: Sha256,
    whole_lines: bool,
    refused: bool,
}

/// The report, and what the next check can go on from. `earlier` entries were not worked out here.
fn ends(
    file: &Path,
    chain: Chain,
    read: Read,
    anchors: Option<&Anchors>,
    anchors_hash: Option<Sha256>,
    earlier: usize,
    whole: bool,
) -> Since {
    let entries = chain.line_no;
    let mut problems = chain.problems;
    let mut anchored = 0;
    if let Some(a) = anchors {
        anchored = a.count;
        let max_anchor = a.max.max(0);
        if max_anchor > entries as i64 {
            let n = entries;
            problems.push(Problem {
                line: n + 1,
                seq: Some(n as i64 + 1),
                problem: format!("the file ends after {n} entries but {max_anchor} were written: entries were cut from the end"),
            });
        }
    }
    let report = Report {
        ok: problems.is_empty(),
        file: std::path::absolute(file)
            .unwrap_or_else(|_| file.to_path_buf())
            .display()
            .to_string(),
        entries,
        anchored,
        anchor_copy: anchors.is_some(),
        head: chain.head,
        problems,
    };
    let checked = (report.ok && read.whole_lines).then(|| {
        let anchors = anchors.zip(anchors_hash).map(|(a, mut h)| {
            feed_anchors(&mut h, &a.held, earlier as i64 + 1, entries as i64);
            finish(&h)
        });
        Checked {
            len: read.len,
            bytes: finish(&read.bytes_hash),
            entries,
            head: report.head.clone(),
            anchors,
        }
    });
    Since {
        report,
        checked,
        whole,
    }
}

/// The chain as the lines are worked out in order: where it stands, and every problem found.
struct Chain<'a> {
    /// How many lines of the file are behind it.
    line_no: usize,
    prev: String,
    head: String,
    expect_seq: i64,
    anchors: Option<&'a BTreeMap<i64, String>>,
    problems: Vec<Problem>,
}

impl<'a> Chain<'a> {
    /// The chain after `earlier` lines, which ended at the hash `prev`.
    fn new(earlier: usize, prev: String, anchors: Option<&'a BTreeMap<i64, String>>) -> Self {
        Chain {
            line_no: earlier,
            head: prev.clone(),
            prev,
            expect_seq: earlier as i64 + 1,
            anchors,
            problems: Vec::new(),
        }
    }

    /// Work out every line that is left in `r`, one at a time, feeding the bytes read to `bytes_hash`. With
    /// `not_below`, a line that claims that entry number or a lower one ends the reading (`refused`): its anchor is
    /// not held.
    fn lines(
        &mut self,
        r: &mut dyn BufRead,
        mut bytes_hash: Sha256,
        not_below: Option<i64>,
    ) -> std::io::Result<Read> {
        let mut len = 0u64;
        let mut whole_lines = true;
        let mut refused = false;
        let mut line = Vec::new();
        loop {
            line.clear();
            if r.read_until(b'\n', &mut line)? == 0 {
                break;
            }
            len += line.len() as u64;
            bytes_hash.update(&line);
            whole_lines = line.last() == Some(&b'\n');
            let text = String::from_utf8_lossy(&line[..line.len() - usize::from(whole_lines)]);
            let seq = self.line(&text);
            if seq.zip(not_below).is_some_and(|(seq, below)| seq <= below) {
                refused = true;
                break;
            }
        }
        Ok(Read {
            len,
            bytes_hash,
            whole_lines,
            refused,
        })
    }

    /// Work out the next line. Every problem is added to `problems`; the entry number the line claims is returned.
    fn line(&mut self, line: &str) -> Option<i64> {
        self.line_no += 1;
        let line_no = self.line_no;
        let problems = &mut self.problems;
        let e = match json::parse(line) {
            Ok(Value::Object(m)) => m,
            _ => {
                problems.push(Problem {
                    line: line_no,
                    seq: None,
                    problem: "this line is not valid JSON".into(),
                });
                self.expect_seq = self.expect_seq.saturating_add(1);
                return None;
            }
        };
        let seq = seq_of(e.get("seq"));
        if seq != Some(self.expect_seq) {
            problems.push(Problem {
                line: line_no,
                seq,
                problem: format!(
                    "expected entry number {} here but found {}: an entry was removed, added or reordered",
                    self.expect_seq,
                    show_seq(seq)
                ),
            });
        }
        let recomputed = entry_hash(&e).unwrap_or_default();
        let stored = e.get("hash");
        let self_ok = stored.and_then(Value::as_str) == Some(recomputed.as_str());
        if !self_ok {
            problems.push(Problem {
                line: line_no,
                seq,
                problem: format!(
                    "the content of this entry does not match its own hash (stored {}, content gives {}): the entry was changed after it was written",
                    short(stored),
                    short_str(&recomputed)
                ),
            });
        }
        // Every line is written in the canonical form, so a line that agrees with its hash but is not in that form
        // was written by someone else: a second copy of a key placed before the real one, say, which a reader sees
        // and the hash does not.
        if self_ok && chain::line(&e).ok().as_deref() != Some(line) {
            problems.push(Problem {
                line: line_no,
                seq,
                problem: "this line is not in the form Workroom writes (the same entry written again gives other text): the line was changed by hand".into(),
            });
        }
        if e.get("prev_hash").and_then(Value::as_str) != Some(self.prev.as_str()) {
            problems.push(Problem {
                line: line_no,
                seq,
                problem: format!(
                    "this entry does not follow from the entry before it (it names {}, the entry before has {}): the chain is broken here",
                    short(e.get("prev_hash")),
                    short_str(&self.prev)
                ),
            });
        }
        if let (Some(anchors), Some(s)) = (self.anchors, seq) {
            match anchors.get(&s) {
                None => problems.push(Problem {
                    line: line_no,
                    seq,
                    problem: "this entry is not known to the anchor copy in the database: it was not written by Workroom".into(),
                }),
                Some(anchor) if Some(anchor.as_str()) != stored.and_then(Value::as_str) && self_ok => {
                    problems.push(Problem {
                        line: line_no,
                        seq,
                        problem: format!(
                            "this entry was rewritten with a fresh hash: the anchor copy in the database holds {}, the file holds {}",
                            short_str(anchor),
                            short(stored)
                        ),
                    })
                }
                Some(_) => {}
            }
        }
        if let Some(h) = stored.and_then(Value::as_str) {
            self.prev = h.to_string();
        }
        self.head = self.prev.clone();
        self.expect_seq = seq.unwrap_or(self.expect_seq).saturating_add(1);
        seq
    }
}

/// The report as text, with what waits to go into the record (`waiting::not_in`).
pub fn text(r: &Report, waiting: &Found) -> String {
    result_text(r) + &waiting_text(waiting)
}

fn waiting_text(waiting: &Found) -> String {
    let mut out = String::new();
    if !waiting.steps.is_empty() {
        out += &format!(
            "WAITING: {} step(s) that happened are not in the record yet: it could not be written just then. They are kept in \
             waiting.ndjson beside it, and Workroom adds them as soon as it can while it runs.\n",
            waiting.steps.len()
        );
    }
    if waiting.damaged > 0 {
        out += &format!(
            "DAMAGED: {} line(s) of waiting.ndjson beside the record, where steps wait to go into it, cannot be read. \
             Workroom keeps the file as it is, under another name, when it starts next, and says so in the record.\n",
            waiting.damaged
        );
    }
    out
}

fn result_text(r: &Report) -> String {
    let mut out = format!("Record file: {}\n", r.file);
    let head: String = r.head.chars().take(16).collect();
    out += &format!(
        "Entries in the file: {}    Entries Workroom wrote (anchor copy): {}    Head: {head}…\n",
        r.entries, r.anchored
    );
    if r.ok && !r.anchor_copy {
        out += "RESULT: INTACT, BY THE CHAIN ALONE. Every entry matches its hash and follows from the one before it. There \
                was no anchor copy to compare with (no database), so a record rewritten whole would look the same.\n";
        return out;
    }
    if r.ok {
        out += "RESULT: INTACT. Every entry matches its hash, follows from the one before it, and matches the anchor copy.\n";
        return out;
    }
    out += &format!(
        "RESULT: TAMPERING FOUND. {} problem(s):\n",
        r.problems.len()
    );
    for p in &r.problems {
        let seq = p.seq.map(|s| format!(" (entry #{s})")).unwrap_or_default();
        out += &format!("  line {}{seq}: {}\n", p.line, p.problem);
    }
    out
}

/// A string as JavaScript's `JSON.stringify` writes it (raw UTF-8; `"`, `\` and controls escaped).
fn js_str(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{8}' => out.push_str("\\b"),
            '\u{c}' => out.push_str("\\f"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out + "\""
}

/// The report as JSON, indented by two.
pub fn json_text(r: &Report, waiting: &Found) -> String {
    let mut out = String::from("{\n");
    out += &format!("  \"ok\": {},\n", r.ok);
    out += &format!("  \"file\": {},\n", js_str(&r.file));
    out += &format!("  \"entries\": {},\n", r.entries);
    out += &format!("  \"anchored\": {},\n", r.anchored);
    out += &format!("  \"anchor_copy\": {},\n", r.anchor_copy);
    out += &format!("  \"head\": {},\n", js_str(&r.head));
    out += &format!("  \"waiting\": {},\n", waiting.steps.len());
    out += &format!("  \"waiting_damaged\": {},\n", waiting.damaged);
    if r.problems.is_empty() {
        out += "  \"problems\": []\n";
    } else {
        out += "  \"problems\": [\n";
        for (n, p) in r.problems.iter().enumerate() {
            out += &format!(
                "    {{\n      \"line\": {},\n      \"seq\": {},\n      \"problem\": {}\n    }}{}\n",
                p.line,
                show_seq(p.seq),
                js_str(&p.problem),
                if n + 1 < r.problems.len() { "," } else { "" }
            );
        }
        out += "  ]\n";
    }
    out + "}\n"
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    /// A folder of its own, gone by the end of the test.
    struct Place(PathBuf);

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    impl Place {
        fn new(name: &str) -> Place {
            let dir =
                std::env::temp_dir().join(format!("ledger-report-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Place(dir)
        }
        fn file(&self) -> PathBuf {
            self.0.join("ledger.ndjson")
        }
    }

    #[test]
    fn an_entry_number_is_a_whole_number_a_double_holds() {
        // An integer, and a double with no fraction: both are entry numbers.
        assert_eq!(seq_of(Some(&Value::Int("7".into()))), Some(7));
        assert_eq!(seq_of(Some(&Value::Float(3.0))), Some(3));
        // A number with a fraction, and one past 9e15, are no entry numbers.
        assert_eq!(seq_of(Some(&Value::Float(2.5))), None);
        assert_eq!(seq_of(Some(&Value::Float(9e15))), None);
        assert_eq!(seq_of(Some(&Value::Float(-(9e15)))), None);
        // Anything else is no entry number.
        assert_eq!(seq_of(Some(&Value::Str("7".into()))), None);
        assert_eq!(seq_of(None), None);
    }

    #[test]
    fn a_record_that_cannot_be_read_is_an_error_not_an_empty_one() {
        use std::os::unix::fs::symlink;
        let p = Place::new("unreadable");
        // A link that points to itself: the record is there and cannot be read.
        symlink(p.file(), p.file()).unwrap();
        let e = verify(&p.file(), None).unwrap_err();
        assert!(e.starts_with("cannot read the record file"), "{e}");
        // A record that is not there is an empty one, and intact.
        let r = verify(&p.0.join("no-such-file.ndjson"), None).unwrap();
        assert!(r.ok && r.entries == 0 && r.anchored == 0);
    }
}
