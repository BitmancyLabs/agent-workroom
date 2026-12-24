//! Where the text of a file went that one side of an update took apart, gave another name, or put into another file,
//! while the other side changed it. Git joins some of that by itself. What it does not join would lose the change
//! without a word: "removed" leaves it out of the new files, and "the changed one" brings the old file back beside them.
//!
//! - **Found by what the files say, never by their names** ([`went`]): of the text the file lost on the one side, at
//!   least half must stand in files that came or changed there. Half is also where git begins to call a file a renamed
//!   one. Below it more of the text is gone than moved, and the person is asked.
//! - **A change counts as brought over only when it is seen there** ([`brought_over`]): each passage the change wrote is
//!   in one of those files and was not before, and each passage it took away is gone from them. What cannot be told
//!   this way is asked about.
//! - A text is read by its lines, a document by its paragraphs, a spreadsheet by its rows. A picture or a scan has
//!   nothing to look for.

use std::collections::{BTreeMap, BTreeSet};

use worktree::{Came, Version};

use super::versions::{words_of, Meeting, TwoVersions};
use super::*;

/// The largest file looked at, and how many files that came or changed are.
const LOOKED_AT: usize = 4 << 20;
const FILES: usize = 300;
/// How many files are named.
const NAMED: usize = 12;

/// What a file says, piece by piece.
#[derive(Clone, Debug, Default)]
pub(super) struct Text {
    pub pieces: Vec<String>,
    /// The same with the spaces as they are: how deep a line stands says what it belongs to in a list, a settings file or
    /// a program, and in a table kept as text the tabs say which column. Empty for a document or a spreadsheet.
    written: Vec<String>,
    /// All of it was read: nothing was left out for its length.
    pub whole: bool,
}

fn tidy(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// None for what has no text that can be read.
pub(super) fn text_of(file: &str, bytes: &[u8]) -> Option<Text> {
    let mut whole = true;
    let pieces: Vec<String> = if office::kind_of(file).is_some() {
        let got = office::read(file, bytes);
        match got["kind"].as_str() {
            Some("document") => {
                let all = got["paragraphs"].as_array()?;
                whole = all.len() < office::PARAGRAPHS;
                all.iter().map(|p| tidy(p.as_str().unwrap_or(""))).collect()
            }
            Some("sheets") => {
                let sheets = got["sheets"].as_array()?;
                whole = sheets.len() < office::SHEETS
                    && sheets.iter().all(|s| {
                        s["more_rows"] == 0
                            && s["unread"] != true
                            && s["rows"].as_array().is_none_or(|r| {
                                r.iter()
                                    .all(|r| r.as_array().is_none_or(|c| c.len() < office::COLUMNS))
                            })
                    });
                sheets
                    .iter()
                    .flat_map(|s| s["rows"].as_array().into_iter().flatten())
                    .map(|row| {
                        // With the empty ones: a figure in the next column is another figure.
                        let cells: Vec<&str> = row
                            .as_array()
                            .into_iter()
                            .flatten()
                            .map(|c| c.as_str().unwrap_or(""))
                            .collect();
                        let end = cells
                            .iter()
                            .rposition(|c| !c.is_empty())
                            .map_or(0, |n| n + 1);
                        tidy(&cells[..end].join(" | "))
                    })
                    .collect()
            }
            _ => return None,
        }
    } else {
        if bytes.contains(&0) {
            return None;
        }
        let lines = std::str::from_utf8(bytes).ok()?.lines();
        let all: Vec<(String, String)> = lines
            .map(|l| (tidy(l), l.trim_end().to_string()))
            .filter(|(said, _)| !said.is_empty())
            .collect();
        let (pieces, written) = all.into_iter().unzip();
        return Some(Text {
            pieces,
            written,
            whole,
        });
    };
    Some(Text {
        pieces: pieces.into_iter().filter(|p| !p.is_empty()).collect(),
        written: Vec::new(),
        whole,
    })
}

/// How many letters and digits a piece has: what it weighs.
fn letters(piece: &str) -> usize {
    piece.chars().filter(|c| c.is_alphanumeric()).count()
}

fn counted(pieces: &[String]) -> BTreeMap<&str, usize> {
    let mut out = BTreeMap::new();
    for p in pieces {
        *out.entry(p.as_str()).or_insert(0) += 1;
    }
    out
}

/// The pieces of `a` that `b` does not have, as often as it has them less.
fn less(a: &[String], b: &[String]) -> Vec<String> {
    let mut there = counted(b);
    a.iter()
        .filter(|p| match there.get_mut(p.as_str()) {
            Some(n) if *n > 0 => {
                *n -= 1;
                false
            }
            _ => true,
        })
        .cloned()
        .collect()
}

fn weigh(pieces: &[String]) -> usize {
    pieces.iter().map(|p| letters(p)).sum()
}

/// What `old` lost, when it was taken apart: all of it is gone from its place, or a good part.
fn lost(old: &[String], left: Option<&[String]>) -> Option<Vec<String>> {
    let lost = less(old, left.unwrap_or_default());
    let total = weigh(&lost);
    // A file that kept its name and most of its text was changed, not taken apart.
    (total > 0 && (left.is_none() || total * 5 >= weigh(old))).then_some(lost)
}

/// The files the text of `old` went to, the most of it first. `left` is what the side that took it apart still has under
/// the old name; `gained` is what each file that came or changed on that side has now and did not have.
fn went(
    old: &[String],
    left: Option<&[String]>,
    gained: &[(impl AsRef<str>, impl AsRef<[String]>)],
) -> Vec<String> {
    let Some(lost) = lost(old, left) else {
        return Vec::new();
    };
    let total = weigh(&lost);
    let lost = counted(&lost);
    let mut covered: BTreeSet<&str> = BTreeSet::new();
    let mut found = Vec::new();
    for (file, pieces) in gained {
        let here: BTreeSet<&str> = pieces
            .as_ref()
            .iter()
            .filter_map(|p| lost.get_key_value(p.as_str()).map(|(p, _)| *p))
            .collect();
        let of = |p: &&str| letters(p) * lost[*p];
        let weight: usize = here.iter().map(of).sum();
        // A line that many files have, a closing word or a total, does not make a file one of these.
        if weight * 20 >= total || here.iter().filter(|p| letters(p) >= 12).count() > 1 {
            found.push((weight, file.as_ref().to_string()));
            covered.extend(here);
        }
    }
    let covered: usize = covered.iter().map(|p| letters(p) * lost[*p]).sum();
    if covered * 2 < total {
        return Vec::new();
    }
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.cmp(&b.1)));
    found.into_iter().map(|(_, f)| f).take(NAMED).collect()
}

/// How alike two passages are, by their words: 1 for the same words.
fn alike(a: &BTreeSet<String>, b: &BTreeSet<String>) -> f64 {
    let all = a.len().max(b.len());
    if all == 0 {
        return 0.0;
    }
    a.intersection(b).count() as f64 / all as f64
}

fn short(piece: &str) -> String {
    format!("\u{201c}{}\u{201d}", clip(piece, 120))
}

/// Whether the pieces both have stand in the same order in both. None when there are too many to tell. A short piece that
/// is there more than once (a closing bracket, "Total") is passed over: which of them is which cannot be told.
fn same_order(a: &[String], b: &[String]) -> Option<bool> {
    let (in_a, in_b) = (counted(a), counted(b));
    let tells = |p: &&String| {
        let most = in_a.get(p.as_str()).max(in_b.get(p.as_str()));
        letters(p) >= 12 || most.is_none_or(|n| *n < 2)
    };
    let a: Vec<String> = a.iter().filter(tells).cloned().collect();
    let b: Vec<String> = b.iter().filter(tells).cloned().collect();
    let common = a.len() - less(&a, &b).len();
    let head = a.iter().zip(&b).take_while(|(x, y)| *x == *y).count();
    let (a, b) = (&a[head..], &b[head..]);
    let tail = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take_while(|(x, y)| x == y)
        .count();
    let (a, b) = (&a[..a.len() - tail], &b[..b.len() - tail]);
    if a.len().saturating_mul(b.len()) > 25_000_000 {
        return None;
    }
    // The longest row of pieces that both have in this order.
    let mut best = vec![0usize; b.len() + 1];
    for x in a {
        let mut above = 0;
        for (n, y) in b.iter().enumerate() {
            let was = best[n + 1];
            best[n + 1] = if x == y { above + 1 } else { was.max(best[n]) };
            above = was;
        }
    }
    Some(head + tail + best[b.len()] == common)
}

/// The lines of a text in which the change only touched the spaces, moving them deeper or to another column: each must
/// stand in the files as the change has it, and no more as it was. Gives the files they are in, or why it does not
/// count. `added` and `gone` are the lines whose words the change wrote or took away.
fn as_deep<'a>(
    start: &Text,
    changed: &Text,
    before: &BTreeMap<String, Text>,
    now: &'a BTreeMap<String, Text>,
    (added, gone): (&[String], &[String]),
) -> Result<BTreeSet<&'a String>, String> {
    // Those of `a` that `b` has less of, but for the ones whose words are other ones too.
    let only_moved = |a: &Text, b: &Text, but: &[String]| {
        let mut but = counted(but);
        let mut out = less(&a.written, &b.written);
        out.retain(|line| match but.get_mut(tidy(line).as_str()) {
            Some(n) if *n > 0 => {
                *n -= 1;
                false
            }
            _ => true,
        });
        out
    };
    let in_all = |of: &BTreeMap<String, Text>, line: &String| {
        of.values()
            .flat_map(|t| &t.written)
            .filter(|l| *l == line)
            .count()
    };
    let (to, from) = (
        only_moved(changed, start, added),
        only_moved(start, changed, gone),
    );
    let mut places = BTreeSet::new();
    for (line, wanted) in counted(&to) {
        let line = &line.to_string();
        let same = changed.written.iter().filter(|l| *l == line).count();
        let there = in_all(now, line);
        // Moved there now, or by the side that took the file apart.
        let by_them = letters(line) >= 12 && there >= same;
        if there < in_all(before, line) + wanted && !by_them {
            return Err(format!(
                "{} does not stand as deep there, or with the same spaces, as the change has it",
                short(line.trim_start())
            ));
        }
        let has = now.iter().filter(|(_, t)| t.written.contains(line));
        places.extend(has.map(|(f, _)| f));
    }
    for (line, taken) in counted(&from) {
        let line = &line.to_string();
        let then = in_all(before, line);
        if in_all(now, line) + taken.min(then) > then {
            return Err(format!(
                "{} still stands there as deep, or with the same spaces, as it did",
                short(line.trim_start())
            ));
        }
    }
    Ok(places)
}

/// Whether the change from `start` to `changed` is in the files its text went to: what each held `before` the agent
/// brought it over, and holds `now`. Gives the files it is in, or why it does not count, in words.
fn brought_over(
    start: &Text,
    changed: &Text,
    before: &BTreeMap<String, Text>,
    now: &BTreeMap<String, Text>,
) -> Result<Vec<String>, String> {
    if !(start.whole && changed.whole) {
        return Err("the file is too long to be compared whole".into());
    }
    let nothing = Text::default();
    let was = |file: &String| before.get(file).unwrap_or(&nothing);
    let fresh: Vec<(&String, Vec<String>)> = now
        .iter()
        .map(|(f, t)| (f, less(&t.pieces, &was(f).pieces)))
        .collect();
    let times = |of: &BTreeMap<String, Text>, piece: &str| {
        of.values()
            .flat_map(|t| &t.pieces)
            .filter(|p| *p == piece)
            .count()
    };
    let (added, gone) = (
        less(&changed.pieces, &start.pieces),
        less(&start.pieces, &changed.pieces),
    );
    let deeper = as_deep(start, changed, before, now, (&added, &gone))?;
    if added.is_empty() && gone.is_empty() && deeper.is_empty() {
        return Err(
            "it changed nothing in the text, so it cannot be told whether it came over".into(),
        );
    }
    match same_order(&start.pieces, &changed.pieces) {
        Some(true) => {}
        Some(false) => return Err("it changed the order of the text as well".into()),
        None => return Err("the file is too long to be compared whole".into()),
    }
    let in_all = |of: &[String], piece: &str| of.iter().filter(|p| *p == piece).count();
    let gone_words: BTreeSet<String> = gone.iter().flat_map(|p| words_of(p)).collect();
    let added_words: Vec<BTreeSet<String>> = added.iter().map(|p| words_of(p)).collect();
    let mut places: BTreeSet<&String> = deeper;
    for (piece, words) in added.iter().zip(&added_words) {
        let wanted = in_all(&added, piece);
        // Word for word, as often as the change has it, and not there before.
        let came: usize = fresh.iter().map(|(_, p)| in_all(p, piece)).sum();
        let whole: Vec<&String> = fresh
            .iter()
            .filter(|(_, p)| p.contains(piece))
            .map(|(f, _)| *f)
            .collect();
        if came >= wanted {
            places.extend(whole);
            continue;
        }
        // The side that took the file apart had made the same change: it is there as often as in the changed file. A short
        // piece may stand there for another reason.
        if letters(piece) >= 12 && times(now, piece) >= in_all(&changed.pieces, piece) {
            places.extend(
                now.iter()
                    .filter(|(_, t)| t.pieces.contains(piece))
                    .map(|(f, _)| f),
            );
            continue;
        }
        // In a passage that side had changed as well: each word the change brought in, together in one passage. A part of
        // them would leave a figure out.
        let new: BTreeSet<&String> = words.iter().filter(|w| !gone_words.contains(*w)).collect();
        let here: Vec<&String> = fresh
            .iter()
            .filter(|(_, p)| {
                wanted == 1
                    && !new.is_empty()
                    && p.iter().any(|p| {
                        let there = words_of(p);
                        new.iter().all(|w| there.contains(*w))
                    })
            })
            .map(|(f, _)| *f)
            .collect();
        if here.is_empty() {
            return Err(format!("{} is in none of them", short(piece)));
        }
        places.extend(here);
    }
    for piece in &gone {
        let (then, still) = (times(before, piece), times(now, piece));
        if then > 0 {
            // Each of them that the change took away.
            if still + in_all(&gone, piece).min(then) > then {
                return Err(format!("{} is still in them", short(piece)));
            }
            places.extend(
                now.iter()
                    .filter(|(f, t)| in_all(&t.pieces, piece) < in_all(&was(f).pieces, piece))
                    .map(|(f, _)| f),
            );
            continue;
        }
        // It was changed or left out when the file was taken apart. One the change only removed must not be there in
        // other words either.
        let words = words_of(piece);
        if added_words.iter().any(|a| alike(a, &words) >= 0.4) {
            continue;
        }
        let near = now
            .values()
            .flat_map(|t| &t.pieces)
            .find(|q| !changed.pieces.contains(q) && alike(&words_of(q), &words) >= 0.6);
        if let Some(q) = near {
            return Err(format!("{} is still in them", short(q)));
        }
    }
    Ok(places.into_iter().cloned().collect())
}

/// Where the text of a file went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Went {
    /// It was this task that took the file apart, not the project.
    pub ours: bool,
    pub files: Vec<String>,
}

/// What a file has now and did not have; none for one with no text.
type Gained = Option<Arc<Vec<String>>>;

/// What was read of the files that came or changed on each side: once for a meeting, however many files are asked about.
/// The first of each pair is this task's side.
#[derive(Default)]
pub(super) struct Read {
    came: [std::sync::OnceLock<Vec<Came>>; 2],
    gained: [Mutex<HashMap<String, Gained>>; 2],
}

/// What is known of where a file's text went.
#[derive(Clone, Debug, Default)]
pub(super) struct Moved {
    pub went: Option<Went>,
    /// It had text that could be looked for.
    pub has_text: bool,
    /// New files that came when it was removed, where it has no text to look for.
    pub came_with: Vec<String>,
}

/// Where the text of a file went that one side does not have any more, or only a part of.
pub(super) fn of(m: &Meeting, two: &TwoVersions) -> Moved {
    let (dir, file) = (&m.dir, &two.file);
    let mut out = Moved::default();
    if m.start.is_empty() || two.start.is_none() {
        return out;
    }
    let sides = [(true, &two.ours), (false, &two.theirs)];
    let removed = sides.iter().find(|(_, v)| v.is_none());
    let Some(old) = read_text(dir, file, two.start.as_ref()) else {
        if let Some((ours, _)) = removed {
            out.came_with = came_with(m, *ours, file);
        }
        return out;
    };
    out.has_text = true;
    let look = |ours: bool, left: Option<&Text>| {
        let files = went_to(m, ours, file, &old, left);
        (!files.is_empty()).then_some(Went { ours, files })
    };
    out.went = match removed {
        Some((ours, _)) => look(*ours, None),
        None => sides
            .iter()
            .find_map(|(ours, v)| look(*ours, Some(&read_text(dir, file, v.as_ref())?))),
    };
    out
}

/// What a file says beside what it said when the two sides parted. A line that was its own all along is no sign that a
/// change came over to it.
fn beside_its_own(text: Text, own: &Text) -> Text {
    Text {
        pieces: less(&text.pieces, &own.pieces),
        written: less(&text.written, &own.written),
        whole: text.whole,
    }
}

/// Whether the change one side made to a file is in the files its text went to on the other, as they are in the task's
/// copy now, or in others the agent `brought` in this turn. Gives those files, or why it does not count.
pub(super) fn came_over(
    m: &Meeting,
    two: &TwoVersions,
    brought: &[String],
) -> Result<Vec<String>, String> {
    let (dir, file) = (&m.dir, &two.file);
    let ((apart, to), changed) = if two.moved_ours() {
        ((&two.ours, &m.ours), &two.theirs)
    } else {
        ((&two.theirs, &m.theirs), &two.ours)
    };
    let unread = || format!("{file} cannot be read");
    let old = read_text(dir, file, two.start.as_ref()).ok_or_else(unread)?;
    let changed = read_text(dir, file, changed.as_ref()).ok_or_else(unread)?;
    let mut places: BTreeSet<&String> = brought.iter().filter(|f| *f != file).collect();
    places.extend(two.moved.went.iter().flat_map(|w| &w.files));
    if places.is_empty() {
        return Err("no other file was changed".into());
    }
    if apart.is_some() {
        places.insert(file);
    }
    let (mut before, mut now) = (BTreeMap::new(), BTreeMap::new());
    for f in places {
        let at = |commit: &str| {
            read_text(dir, f, worktree::version_at(dir, commit, f).as_ref()).unwrap_or_default()
        };
        // What is left under the old name was the text itself.
        let own = if f == file {
            Text::default()
        } else {
            at(&m.start)
        };
        before.insert(f.clone(), beside_its_own(at(to), &own));
        let Some(is) = text_now(dir, f) else {
            if two.moved.went.as_ref().is_some_and(|w| w.files.contains(f)) {
                return Err(format!("{f} cannot be read any more"));
            }
            continue;
        };
        now.insert(f.clone(), beside_its_own(is, &own));
    }
    // What is left under the old name is as the side that took it apart has it, too.
    if let Some(left) = read_text(dir, file, apart.as_ref()) {
        let is = now.get(file).cloned().ok_or_else(unread)?;
        let was = BTreeMap::from([(file.clone(), changed.clone())]);
        brought_over(&old, &left, &was, &BTreeMap::from([(file.clone(), is)]))?;
    }
    let found = brought_over(&old, &changed, &before, &now)?;
    Ok(match &two.moved.went {
        Some(w) if found.is_empty() => w.files.clone(),
        _ => found,
    })
}

/// What `v` says; none when it has no text or is too big.
fn read_text(dir: &Path, file: &str, v: Option<&Version>) -> Option<Text> {
    let (bytes, cut) = worktree::read(dir, v.filter(|v| v.is_plain())?, LOOKED_AT).ok()?;
    (!cut).then(|| text_of(file, &bytes)).flatten()
}

/// What a file of the task's copy says now. One that a link leads to is not read, also where a folder on the way is the
/// link: it could be any file of this computer.
fn text_now(dir: &Path, file: &str) -> Option<Text> {
    let at = dir.canonicalize().ok()?.join(file);
    if at.canonicalize().ok()? != at {
        return None;
    }
    let there = std::fs::symlink_metadata(&at).ok()?;
    if !there.is_file() || there.len() > LOOKED_AT as u64 {
        return None;
    }
    text_of(file, &std::fs::read(at).ok()?)
}

/// The files that came or changed on a side since the two parted, new ones first.
fn came(m: &Meeting, ours: bool) -> &[Came] {
    let to = if ours { &m.ours } else { &m.theirs };
    m.read.came[usize::from(!ours)]
        .get_or_init(|| worktree::came(&m.dir, &m.start, to).unwrap_or_default())
}

/// Where the text of `file` went on the side that has `left` of it.
fn went_to(m: &Meeting, ours: bool, file: &str, old: &Text, left: Option<&Text>) -> Vec<String> {
    let left = left.map(|t| t.pieces.as_slice());
    if lost(&old.pieces, left).is_none() {
        return Vec::new();
    }
    let end = |f: &str| {
        Path::new(f)
            .extension()
            .map(|e| e.to_string_lossy().to_lowercase())
    };
    let kind = end(file);
    let mut looked_at: Vec<&Came> = came(m, ours).iter().filter(|c| c.file != file).collect();
    looked_at.sort_by_key(|c| end(&c.file) != kind);
    looked_at.truncate(FILES);
    let gained = gained(m, ours, &looked_at);
    let gained: Vec<(&str, &[String])> = gained
        .iter()
        .map(|(f, pieces)| (*f, pieces.as_slice()))
        .collect();
    went(&old.pieces, left, &gained)
}

/// What each of these files has now and did not have before. Read once each, all of them in one go.
fn gained<'a>(m: &Meeting, ours: bool, of: &[&'a Came]) -> Vec<(&'a str, Arc<Vec<String>>)> {
    let mut known = lock(&m.read.gained[usize::from(!ours)]);
    let new: Vec<&&Came> = of.iter().filter(|c| !known.contains_key(&c.file)).collect();
    let versions: Vec<(&str, &Version)> = new
        .iter()
        .flat_map(|c| {
            let was = c.was.as_ref().filter(|v| v.is_plain());
            [Some(&c.now), was].map(|v| v.map(|v| (c.file.as_str(), v)))
        })
        .flatten()
        .collect();
    let mut said: HashMap<&str, Vec<Option<Text>>> = HashMap::new();
    let objects: Vec<&Version> = versions.iter().map(|(_, v)| *v).collect();
    // What could not be read stays unknown, as a file without text is.
    let _ = worktree::read_each(&m.dir, &objects, LOOKED_AT, |n, bytes| {
        let file = versions[n].0;
        let text = bytes.and_then(|b| text_of(file, b));
        said.entry(file).or_default().push(text);
    });
    for c in new {
        let mut texts = said.remove(c.file.as_str()).unwrap_or_default().into_iter();
        let now = texts.next().flatten();
        let was = texts.next().flatten().unwrap_or_default();
        let pieces = now.map(|now| Arc::new(less(&now.pieces, &was.pieces)));
        known.insert(c.file.clone(), pieces);
    }
    of.iter()
        .filter_map(|c| Some((c.file.as_str(), known.get(&c.file)?.clone()?)))
        .collect()
}

/// New files that came when `file` was removed, those of the same kind first: for one whose text cannot be read.
fn came_with(m: &Meeting, ours: bool, file: &str) -> Vec<String> {
    let end = Path::new(file).extension();
    let new = came(m, ours).iter().filter(|c| c.was.is_none());
    let mut new: Vec<String> = new.map(|c| c.file.clone()).collect();
    new.sort_by_key(|f| Path::new(f).extension() != end);
    new.truncate(5);
    new
}

#[cfg(test)]
mod tests {
    use super::*;

    const REPORT: [&str; 8] = [
        "Chapter 1",
        "Sales rose in every region this autumn.",
        "Chapter 2",
        "The new shop opened in October.",
        "Chapter 3",
        "The figure for the north is 4,100.",
        "Chapter 4",
        "Next year begins with a fair in Leipzig.",
    ];

    fn all(p: &[&str]) -> Vec<String> {
        p.iter().map(|p| p.to_string()).collect()
    }

    fn text(p: &[&str]) -> Text {
        text_of("a.md", p.join("\n").as_bytes()).unwrap()
    }

    fn chapters() -> Vec<(String, Vec<String>)> {
        (0..4)
            .map(|n| {
                (
                    format!("chapter {}.md", n + 1),
                    all(&REPORT[n * 2..n * 2 + 2]),
                )
            })
            .collect()
    }

    fn files(of: &[(&str, &[&str])]) -> BTreeMap<String, Text> {
        of.iter().map(|(f, p)| (f.to_string(), text(p))).collect()
    }

    #[test]
    fn a_file_taken_apart_is_found_by_what_the_new_files_say() {
        let old = all(&REPORT);
        let mut found = went(&old, None, &chapters());
        found.sort();
        assert_eq!(
            found,
            [
                "chapter 1.md",
                "chapter 2.md",
                "chapter 3.md",
                "chapter 4.md"
            ]
        );
        // Put into one file with others, or given another name and changed a little.
        let mut one = all(&["All reports"]);
        one.extend(old[..7].to_vec());
        assert_eq!(went(&old, None, &[("all.md", one)]), ["all.md"]);
        // Less than half of it is anywhere: it was removed.
        assert!(went(&old, None, &chapters()[..1]).is_empty());
        assert!(went(
            &old,
            None,
            &[("other.md", all(&["Chapter 1", "Something else"]))]
        )
        .is_empty());
    }

    #[test]
    fn a_file_that_gave_half_away_is_found_and_one_that_was_only_changed_is_not() {
        let old = all(&REPORT);
        assert_eq!(went(&old, Some(&old[..4]), &chapters()[2..]).len(), 2);
        // One sentence was changed, and happens to stand in a new file.
        let mut changed = old.clone();
        changed[0] = "Chapter one".into();
        assert!(went(&old, Some(&changed), &chapters()).is_empty());
    }

    #[test]
    fn a_change_counts_only_when_it_is_seen_in_the_new_files() {
        let mut edit = REPORT;
        edit[5] = "The figure for the north is 4,700.";
        let (start, edit) = (text(&REPORT), text(&edit));
        let two = ("chapter 2.md", &REPORT[2..4]);
        let before = files(&[two, ("chapter 3.md", &REPORT[4..6])]);
        let is = |third: &[&str]| {
            brought_over(
                &start,
                &edit,
                &before,
                &files(&[two, ("chapter 3.md", third)]),
            )
        };
        assert_eq!(
            is(&["Chapter 3", "The figure for the north is 4,700."]).unwrap(),
            ["chapter 3.md"]
        );
        // In a passage that was changed there too.
        assert!(is(&["Chapter 3", "In the north: 4,700 this year."]).is_ok());
        assert!(is(&REPORT[4..6]).unwrap_err().contains("4,700"));
        // The new figure beside the old one.
        let both = [
            "Chapter 3",
            "The figure for the north is 4,100.",
            "The figure for the north is 4,700.",
        ];
        assert!(is(&both).unwrap_err().contains("still in them"));
        // Nothing of the text changed: only its look did, which is not read.
        assert!(brought_over(&start, &start, &before, &before).is_err());
        let cut = Text {
            whole: false,
            ..edit.clone()
        };
        assert!(brought_over(&start, &cut, &before, &before)
            .unwrap_err()
            .contains("too long"));
    }

    #[test]
    fn a_passage_that_was_only_removed_must_be_gone_there_too() {
        let mut less = REPORT.to_vec();
        less.remove(5);
        let (start, edit) = (text(&REPORT), text(&less));
        let before = files(&[("chapter 3.md", &REPORT[4..6])]);
        let is = |before: &BTreeMap<String, Text>, now: &[&str]| {
            brought_over(&start, &edit, before, &files(&[("chapter 3.md", now)]))
        };
        assert_eq!(is(&before, &["Chapter 3"]).unwrap(), ["chapter 3.md"]);
        assert!(is(&before, &REPORT[4..6]).is_err());
        // Whoever took the file apart had put it in other words.
        let other = ["Chapter 3", "The figure for the whole north is 4,100."];
        let before = files(&[("chapter 3.md", &other)]);
        assert!(is(&before, &other).unwrap_err().contains("whole north"));
        assert!(is(&before, &["Chapter 3"]).is_ok());
    }

    #[test]
    fn every_change_has_to_come_over_not_just_one() {
        let mut edit = REPORT;
        edit[1] = "Sales rose in every region but one.";
        edit[5] = "The figure for the north is 4,700.";
        let as_files = |of: &[(String, Vec<String>)]| -> BTreeMap<String, Text> {
            of.iter()
                .map(|(f, p)| (f.clone(), text_of(f, p.join("\n").as_bytes()).unwrap()))
                .collect()
        };
        let (before, mut now) = (as_files(&chapters()), chapters());
        now[2].1[1] = edit[5].into();
        let why = brought_over(&text(&REPORT), &text(&edit), &before, &as_files(&now)).unwrap_err();
        assert!(why.contains("every region but one"), "{why}");
        now[0].1[1] = edit[1].into();
        assert_eq!(
            brought_over(&text(&REPORT), &text(&edit), &before, &as_files(&now)).unwrap(),
            ["chapter 1.md", "chapter 3.md"]
        );
    }

    #[test]
    fn what_has_no_text_is_not_looked_for() {
        assert!(text_of("a.png", b"\x89PNG\0\0").is_none());
        assert!(text_of("a.docx", b"PK\0").is_none());
        assert_eq!(
            text_of("a.md", b"One  two\n\n---\nthree\n").unwrap().pieces,
            ["One two", "---", "three"]
        );
    }

    #[test]
    fn a_file_behind_a_link_is_not_read() {
        let top = std::env::temp_dir().join(format!("workroom-moved-link-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        let (copy, outside) = (top.join("copy"), top.join("outside"));
        std::fs::create_dir_all(copy.join("real")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        for at in [copy.join("real/a.md"), outside.join("a.md")] {
            std::fs::write(at, "Some words").unwrap();
        }
        std::os::unix::fs::symlink(&outside, copy.join("folder")).unwrap();
        std::os::unix::fs::symlink(outside.join("a.md"), copy.join("link.md")).unwrap();
        assert!(text_now(&copy, "real/a.md").is_some());
        for file in ["folder/a.md", "link.md", "../outside/a.md", "none.md"] {
            assert!(text_now(&copy, file).is_none(), "{file}");
        }
        std::fs::remove_dir_all(&top).unwrap();
    }

    fn over(
        start: &[&str],
        edit: &[&str],
        before: &[&str],
        now: &[&str],
    ) -> Result<Vec<String>, String> {
        brought_over(
            &text(start),
            &text(edit),
            &files(&[("n.md", before)]),
            &files(&[("n.md", now)]),
        )
    }

    #[test]
    fn a_line_added_a_second_time_has_to_come_though_it_stands_there_once() {
        let start = [
            "Anna",
            "Send the invoice to the customer",
            "Bert",
            "Call the customer back",
        ];
        let edit = [
            "Anna",
            "Send the invoice to the customer",
            "Bert",
            "Call the customer back",
            "Send the invoice to the customer",
        ];
        assert!(over(&start, &edit, &start, &start).is_err());
    }

    #[test]
    fn of_two_new_lines_that_are_the_same_both_have_to_come() {
        let start = ["Hours", "Total"];
        let edit = [
            "Hours",
            "Monday | 8 hours | Leipzig",
            "Monday | 8 hours | Leipzig",
            "Total",
        ];
        let now = ["Hours", "Monday | 8 hours | Leipzig", "Total"];
        assert!(over(&start, &edit, &start, &now).is_err());
    }

    #[test]
    fn a_line_removed_in_two_places_has_to_be_gone_from_both() {
        let start = [
            "A",
            "Pay the deposit of 500",
            "B",
            "Pay the deposit of 500",
            "C",
        ];
        let edit = ["A", "B", "C"];
        let now = ["A", "B", "Pay the deposit of 500", "C"];
        assert!(over(&start, &edit, &start, &now).is_err());
    }

    #[test]
    fn in_a_reworded_passage_every_new_word_has_to_be_there() {
        let start = ["Title", "The rent is 900 and due on the first."];
        let edit = ["Title", "The rent is 1,200 and due on the fifth."];
        let before = ["Title", "Rent: 900, always due on the first."];
        let now = ["Title", "Rent: 900, always due on the fifth."];
        assert!(over(&start, &edit, &before, &now).is_err());
    }

    #[test]
    fn new_words_in_several_other_lines_are_not_the_change() {
        let start = ["Title", "The price is 100 euros."];
        let edit = ["Title", "The price is 250 euros including tax until March."];
        let before = ["Title", "Price: 100 euros."];
        let now = [
            "Title",
            "Price: 100 euros.",
            "Including a note on tax.",
            "Open until six.",
        ];
        assert!(over(&start, &edit, &before, &now).is_err());
    }

    #[test]
    fn a_new_order_beside_a_small_change_is_asked_about() {
        let start = [
            "Mix the flour",
            "Add the eggs",
            "Bake for an hour",
            "Note one",
        ];
        let edit = [
            "Add the eggs",
            "Mix the flour",
            "Bake for an hour",
            "Note two",
        ];
        let now = [
            "Mix the flour",
            "Add the eggs",
            "Bake for an hour",
            "Note two",
        ];
        assert!(over(&start, &edit, &start, &now).is_err());
    }

    #[test]
    fn a_line_moved_deeper_has_to_stand_as_deep_there() {
        let t = |s: &str| text_of("a.yaml", s.as_bytes()).unwrap();
        let over = |start: &str, edit: &str, now: &str| {
            let of = |s: &str| BTreeMap::from([("n.yaml".to_string(), t(s))]);
            brought_over(&t(start), &t(edit), &of(start), &of(now))
        };
        let start = "north:\n  open: yes\nsouth: closed for the winter\n";
        let edit = "north:\n  open: yes\n  shop:\n    south: closed for the winter\n";
        assert_eq!(over(start, edit, edit).unwrap(), ["n.yaml"]);
        // The new line came, and what was to stand under it did not move.
        let half = "north:\n  open: yes\n  shop:\nsouth: closed for the winter\n";
        assert!(over(start, edit, half).unwrap_err().contains("as deep"));
        // It stands there twice now.
        let twice = format!("{edit}south: closed for the winter\n");
        assert!(over(start, edit, &twice).unwrap_err().contains("still"));
        // Another line was moved in its place.
        let start = "def pay(x):\n    send(x)\n    log(x)\n";
        let edit = "def pay(x):\n    if x.open:\n        send(x)\n    log(x)\n";
        let other = "def pay(x):\n    if x.open:\n        log(x)\n    send(x)\n";
        assert!(over(start, edit, edit).is_ok());
        assert!(over(start, edit, other).is_err());
        // Nothing but the depth was changed.
        assert!(over("a line\n", "  a line\n", "  a line\n").is_ok());
        assert!(over("a line\n", "  a line\n", "a line\n").is_err());
        // The side that took the file apart has everything deeper: the words are there, the depth is another.
        assert!(over("a: 1\nb: 2\n", "a: 1\nb: 3\n", "a: 1\nb: 3\n").is_ok());
    }

    #[test]
    fn a_figure_moved_a_tab_further_has_to_stand_there() {
        let t = |s: &str| text_of("a.tsv", s.as_bytes()).unwrap();
        let over = |start: &str, edit: &str, now: &str| {
            let of = |s: &str| BTreeMap::from([("n.tsv".to_string(), t(s))]);
            brought_over(&t(start), &t(edit), &of(start), &of(now))
        };
        let start = "town\tMay\tJune\nLeipzig\t400\nHalle\t20\n";
        let edit = "town\tMay\tJune\nLeipzig\t\t400\nHalle\t30\n";
        assert!(over(start, edit, edit).is_ok());
        let half = "town\tMay\tJune\nLeipzig\t400\nHalle\t30\n";
        assert!(over(start, edit, half).unwrap_err().contains("same spaces"));
    }

    #[test]
    fn a_line_a_file_had_for_its_own_is_not_the_change() {
        let own = text(&["Handbook", "Approved by the board."]);
        let start = text(&REPORT);
        let edit = text(&[&REPORT[..], &["Approved by the board."]].concat());
        let there = |rest: &[&str]| {
            let all = text(&[&["Handbook", "Approved by the board."], rest].concat());
            BTreeMap::from([("handbook.md".to_string(), beside_its_own(all, &own))])
        };
        let (before, with) = (
            there(&REPORT),
            there(&[&REPORT[..], &["Approved by the board."]].concat()),
        );
        assert!(brought_over(&start, &edit, &before, &before).is_err());
        // The side that took the file apart had added it as well, and the agent.
        assert!(brought_over(&start, &edit, &with, &with).is_ok());
        assert!(brought_over(&start, &edit, &before, &with).is_ok());
    }

    #[test]
    fn marks_without_a_letter_count_too() {
        let start = ["Anna", "---", "Bert is here"];
        let edit = ["Anna", "***", "Bert is there"];
        assert!(over(&start, &edit, &start, &edit).is_ok());
        assert!(over(&start, &edit, &start, &["Anna", "---", "Bert is there"]).is_err());
    }

    #[test]
    fn a_block_with_the_same_closing_lines_as_others_is_no_new_order() {
        let start = ["fn a", "}", "fn b", "}"];
        let edit = ["fn b", "}", "fn c", "}"];
        assert!(over(&start, &edit, &start, &edit).is_ok());
    }

    #[test]
    fn a_figure_in_the_next_column_is_another_figure() {
        let row = |cells: &str| Text {
            pieces: vec![cells.into()],
            whole: true,
            ..Text::default()
        };
        let of = |cells: &str| BTreeMap::from([("n.xlsx".to_string(), row(cells))]);
        let (start, edit) = (row("Rent | 100"), row("Rent | | 100"));
        let (before, now) = (of("Rent | 100"), of("Rent | | 100"));
        assert!(brought_over(&start, &edit, &before, &now).is_ok());
        assert!(brought_over(&start, &edit, &before, &before).is_err());
    }

    #[test]
    fn a_line_like_others_that_was_added_is_no_new_order() {
        let start = ["fn a", "end", "fn b", "end"];
        let edit = ["fn new", "end", "fn a", "end", "fn b", "end"];
        assert!(over(&start, &edit, &start, &edit).is_ok());
    }
}
