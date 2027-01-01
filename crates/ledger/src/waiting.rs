//! The steps that wait to go into the record: each happened, and the record could not take it at that moment (its
//! database was locked, its disk stalled). They are kept in one file beside the record, `waiting.ndjson`, readable by
//! its owner only, one step per line in the order they happened, until each is an entry like any other.
//!
//! The file is not a second record: nothing in it counts as recorded, and it is gone when nothing waits. It is always
//! written whole to a new file and moved into place, so a stop leaves the old one or the new one, never half of one.
//! Each step has an id, which its entry carries too (`detail.late.id`), so that after a stop it can be told whether
//! an entry was made of it already; and each line has a SHA-256 of itself, so that a damaged one is known.

use std::fs::{self, File, OpenOptions};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use crate::json::{self, Map, Value};

/// One step that happened and is not in the record yet.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    pub id: String,
    /// When it happened, in whole seconds of Unix time.
    pub at: u64,
    pub actor: String,
    pub action: String,
    pub subject: String,
    pub detail: Map,
    /// The hash of the entry an append made of it that failed and could not be taken back (`Failed::may_stand`): the
    /// step is in the record already if that entry is.
    pub maybe: Option<String>,
}

/// The file of waiting steps of the record `record`.
pub fn file_of(record: &Path) -> PathBuf {
    record.with_file_name("waiting.ndjson")
}

/// Where [`save`] writes the file before it is moved into place.
pub fn new_file_of(record: &Path) -> PathBuf {
    record.with_file_name("waiting.ndjson.new")
}

impl Step {
    /// The detail of the entry made of it: its own, and `late` with when it happened and its id.
    pub fn entry_detail(&self) -> Map {
        let mut detail = self.detail.clone();
        let mut late = Map::new();
        late.insert("happened".into(), Value::Int(self.at.to_string()));
        late.insert("id".into(), Value::Str(self.id.clone()));
        detail.insert("late".into(), Value::Object(late));
        detail
    }

    /// The pieces of text a line of the record has when an entry was made of this step.
    pub fn marks(&self) -> Vec<String> {
        let mut marks = vec![format!(
            "\"late\":{{\"happened\":{},\"id\":\"{}\"}}",
            self.at, self.id
        )];
        marks.extend(
            self.maybe
                .iter()
                .map(|hash| format!("\"hash\":\"{hash}\",\"org\":")),
        );
        marks
    }

    fn line(&self) -> Result<String, String> {
        let mut m = Map::new();
        m.insert("id".into(), Value::Str(self.id.clone()));
        m.insert("happened".into(), Value::Int(self.at.to_string()));
        m.insert("actor".into(), Value::Str(self.actor.clone()));
        m.insert("action".into(), Value::Str(self.action.clone()));
        m.insert("subject".into(), Value::Str(self.subject.clone()));
        m.insert("detail".into(), Value::Object(self.detail.clone()));
        if let Some(hash) = &self.maybe {
            m.insert("maybe".into(), Value::Str(hash.clone()));
        }
        m.insert(
            "sum".into(),
            Value::Str(crate::entry_hash(&without_sum(&m))?),
        );
        json::canonical(&Value::Object(m))
    }

    /// The step a line holds; None when the line is damaged.
    fn read(line: &str) -> Option<Step> {
        let Ok(Value::Object(mut m)) = json::parse(line) else {
            return None;
        };
        let sum = m.get("sum").and_then(Value::as_str)?.to_string();
        if crate::entry_hash(&without_sum(&m)).ok()? != sum {
            return None;
        }
        let words = |m: &Map, key: &str| m.get(key).and_then(Value::as_str).map(str::to_string);
        let at = match m.get("happened") {
            Some(Value::Int(n)) => n.parse().ok()?,
            _ => return None,
        };
        Some(Step {
            id: words(&m, "id").filter(|id| is_id(id))?,
            at,
            actor: words(&m, "actor")?,
            action: words(&m, "action")?,
            subject: words(&m, "subject")?,
            maybe: words(&m, "maybe"),
            detail: match m.remove("detail") {
                Some(Value::Object(d)) => d,
                _ => return None,
            },
        })
    }
}

fn without_sum(m: &Map) -> Map {
    let mut m = m.clone();
    m.remove("sum");
    m
}

fn is_id(id: &str) -> bool {
    id.len() >= 16 && id.bytes().all(|b| b.is_ascii_hexdigit())
}

/// What the file of waiting steps holds.
#[derive(Debug, Default, PartialEq)]
pub struct Found {
    pub steps: Vec<Step>,
    /// How many of its lines are damaged.
    pub damaged: usize,
}

/// Read the file of waiting steps of `record`. None when there is none.
pub fn read(record: &Path) -> Result<Option<Found>, String> {
    let file = file_of(record);
    let bytes = match fs::read(&file) {
        Ok(b) => b,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => {
            return Err(format!(
                "cannot read the steps that wait to go into the record, {}: {e}",
                file.display()
            ))
        }
    };
    let mut found = Found::default();
    for line in bytes.split(|b| *b == b'\n').filter(|l| !l.is_empty()) {
        match std::str::from_utf8(line).ok().and_then(Step::read) {
            Some(step) => found.steps.push(step),
            None => found.damaged += 1,
        }
    }
    Ok(Some(found))
}

/// The steps of the file that are not in the record's text, and how many lines of the file are damaged: what a check
/// of the record says is waiting. A step whose entry was made a moment ago may still be in the file.
pub fn not_in(found: Found, record_text: &str) -> Found {
    Found {
        damaged: found.damaged,
        steps: found
            .steps
            .into_iter()
            .filter(|s| !s.marks().iter().any(|m| record_text.contains(m.as_str())))
            .collect(),
    }
}

/// Make the file hold `steps` and nothing else, flushed to disk; no steps, no file.
pub fn save<'a>(record: &Path, steps: impl Iterator<Item = &'a Step>) -> Result<(), String> {
    let mut text = String::new();
    for step in steps {
        text += &step.line()?;
        text.push('\n');
    }
    let file = file_of(record);
    let failed = |e: std::io::Error| format!("cannot write {}: {e}", file.display());
    if text.is_empty() {
        return match fs::remove_file(&file) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(failed(e)),
            _ => Ok(()),
        };
    }
    let new = new_file_of(record);
    write_new(&new, text.as_bytes())
        .and_then(|_| fs::rename(&new, &file))
        .and_then(|_| flush_folder(&file))
        .map_err(|e| {
            let _ = fs::remove_file(&new);
            failed(e)
        })
}

/// Keep a damaged file of waiting steps as it is, under a name of its own beside the record. Gives that name.
pub fn set_aside(record: &Path, at: u64) -> Result<String, String> {
    let file = file_of(record);
    let failed = |e: std::io::Error| format!("cannot set {} aside: {e}", file.display());
    let bytes = fs::read(&file).map_err(failed)?;
    for n in 1u32.. {
        let name = match n {
            1 => format!("waiting.damaged-{at}"),
            n => format!("waiting.damaged-{at}.{n}"),
        };
        let kept = record.with_file_name(&name);
        if kept.symlink_metadata().is_ok() {
            continue;
        }
        write_new(&kept, &bytes)
            .and_then(|_| flush_folder(&kept))
            .map_err(failed)?;
        return Ok(name);
    }
    Err(format!(
        "no name left to set {} aside under",
        file.display()
    ))
}

/// Write a file made anew, for its owner only, and flush it to disk.
fn write_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    // One that an earlier try left is no use; a link put there is removed, not followed.
    let _ = fs::remove_file(path);
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)?;
    f.write_all(bytes)?;
    f.sync_all()
}

/// Flush the folder a file is in, so that the file's name is on the disk too.
fn flush_folder(file: &Path) -> std::io::Result<()> {
    File::open(file.parent().unwrap_or(Path::new(".")))?.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Place(PathBuf);

    impl Drop for Place {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    impl Place {
        fn new(name: &str) -> Place {
            let dir =
                std::env::temp_dir().join(format!("ledger-waiting-{}-{name}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Place(dir)
        }
        fn record(&self) -> PathBuf {
            self.0.join("ledger.ndjson")
        }
    }

    fn step(n: u64) -> Step {
        Step {
            id: format!("{n:032x}"),
            at: 1000 + n,
            actor: "person".into(),
            action: "prompt.send".into(),
            subject: "task/1".into(),
            detail: Map::from([("text".into(), Value::Str("né\nw \"quoted\"".into()))]),
            maybe: (n == 2).then(|| "abc".into()),
        }
    }

    #[test]
    fn steps_come_back_as_they_were_kept_and_no_steps_leave_no_file() {
        use std::os::unix::fs::PermissionsExt;
        let p = Place::new("round");
        assert_eq!(read(&p.record()).unwrap(), None);
        let steps = [step(1), step(2)];
        save(&p.record(), steps.iter()).unwrap();
        let found = read(&p.record()).unwrap().unwrap();
        assert_eq!((found.steps.as_slice(), found.damaged), (&steps[..], 0));
        let mode = fs::metadata(file_of(&p.record()))
            .unwrap()
            .permissions()
            .mode();
        assert_eq!(mode & 0o777, 0o600);
        save(&p.record(), [].iter()).unwrap();
        assert!(!file_of(&p.record()).exists());
        save(&p.record(), [].iter()).unwrap();
    }

    #[test]
    fn a_damaged_line_is_counted_and_the_whole_file_is_kept_aside() {
        let p = Place::new("damaged");
        save(&p.record(), [step(1), step(2), step(3)].iter()).unwrap();
        let file = file_of(&p.record());
        // One word of the second step changed, and half a line at the end.
        let text = fs::read_to_string(&file).unwrap();
        let hurt = text.replacen("\"happened\":1002", "\"happened\":1009", 1) + "{\"id\":\"00";
        fs::write(&file, &hurt).unwrap();
        let found = read(&p.record()).unwrap().unwrap();
        assert_eq!((found.steps, found.damaged), (vec![step(1), step(3)], 2));
        for want in ["waiting.damaged-7", "waiting.damaged-7.2"] {
            let name = set_aside(&p.record(), 7).unwrap();
            assert_eq!(name, want);
            assert_eq!(fs::read_to_string(p.0.join(name)).unwrap(), hurt);
        }
    }

    /// One line of the file as `read` takes it: a step with the id given, and its own hash over the rest.
    fn line_with_id(id: &str) -> String {
        let mut m = Map::new();
        m.insert("id".into(), Value::Str(id.into()));
        m.insert("happened".into(), Value::Int("1000".into()));
        m.insert("actor".into(), Value::Str("person".into()));
        m.insert("action".into(), Value::Str("prompt.send".into()));
        m.insert("subject".into(), Value::Str("task/1".into()));
        m.insert("detail".into(), Value::Object(Map::new()));
        let sum = crate::entry_hash(&without_sum(&m)).unwrap();
        m.insert("sum".into(), Value::Str(sum));
        json::canonical(&Value::Object(m)).unwrap()
    }

    #[test]
    fn an_id_that_is_not_one_is_damaged_not_a_step() {
        let p = Place::new("bad-id");
        let good = line_with_id(&"0".repeat(32));
        // Too short, and not all hex: each line's own hash agrees, so only the id refuses it.
        let bad = ["", "0123456789abcde", "0123456789abcdefg"];
        let text = [good]
            .into_iter()
            .chain(bad.map(line_with_id))
            .collect::<Vec<_>>()
            .join("\n");
        fs::write(file_of(&p.record()), format!("{text}\n")).unwrap();
        let found = read(&p.record()).unwrap().unwrap();
        assert_eq!(found.steps.len(), 1, "{:?}", found);
        assert_eq!(found.damaged, bad.len());
    }

    #[test]
    fn a_file_of_waiting_steps_that_cannot_be_read_is_an_error() {
        use std::os::unix::fs::symlink;
        let p = Place::new("waiting-unreadable");
        let file = file_of(&p.record());
        // A link that points to itself: not "nothing waits", but an error said of the file.
        symlink(&file, &file).unwrap();
        let e = read(&p.record()).unwrap_err();
        assert!(e.starts_with("cannot read the steps that wait"), "{e}");
    }

    #[test]
    fn steps_that_cannot_be_written_are_an_error_and_leave_nothing_half_made() {
        let p = Place::new("waiting-unwritable");
        // A folder stands where the file of waiting steps would be: it cannot be written over.
        fs::create_dir(file_of(&p.record())).unwrap();
        let e = save(&p.record(), [step(1)].iter()).unwrap_err();
        assert!(e.contains("cannot write"), "{e}");
        assert!(
            !new_file_of(&p.record()).exists(),
            "the file made anew is taken away"
        );
        // With no steps to save the file is removed; here that removal fails, and it is an error.
        assert!(save(&p.record(), [].iter()).is_err());
    }

    #[test]
    fn a_step_whose_entry_is_in_the_record_does_not_wait() {
        let (one, two, three) = (step(1), step(2), step(3));
        let entry = json::canonical(&Value::Object(one.entry_detail())).unwrap();
        // The second one's failed append stands after all: its entry has the hash that was kept.
        let text = format!("{entry}\n{{\"hash\":\"abc\",\"org\":\"local\"}}\n");
        let found = Found {
            steps: vec![one, two, three.clone()],
            damaged: 1,
        };
        let left = not_in(found, &text);
        assert_eq!((left.steps, left.damaged), (vec![three], 1));
    }
}
