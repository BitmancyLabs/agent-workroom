//! A named agent's skills: longer how-tos the person approved for it, in a folder beside the agent's own file, each in the
//! common format of agentskills.io: `agents/ID/skills/NAME/SKILL.md`.
//!
//! ```text
//! ---
//! name: "clean-stock-list"
//! description: "Cleans the stock list before it is counted. Use it when a stock list comes in."
//! metadata:
//!   workroom-date: "2026-12-24"
//!   workroom-task: "#134 Count the stock"
//! ---
//!
//! 1. Take out the rows with no article number.
//! ```
//!
//! The header is YAML, since other programs write such files too. Of it only `name`, `description` and Workroom's own two
//! lines under `metadata` are read. Any other key (`allowed-tools` too) and any other file of the folder are kept as they
//! are and not used: a skill is words, and what an agent may do is never read from it.
//!
//! What a skill says is one text here ([`words`]): the line that says what it is for, an empty line, and the steps. So
//! it is suggested, compared, approved and undone as a note is (`notes.rs`), whose reading of files this uses.

use std::ops::Range;
use std::path::{Path, PathBuf};

use super::id_ok;
use super::notes::{self, beside, there, Listed, Note};
use crate::yaml::{self, Entry, Node};

/// The most skills one agent has.
pub const MAX_SKILLS: usize = 10;
/// The longest line that says what a skill is for, as the format has it, and the longest text, in characters.
pub const MAX_ABOUT: usize = 1024;
pub const MAX_TEXT: usize = 20_000;
const MAX_NAME: usize = 64;
/// The most folders looked at for one agent, and the longest file.
const MAX_FOLDERS: usize = 200;
const MAX_BYTES: u64 = 96 << 10;
/// The most other files of a skill's folder that are named.
const MAX_NAMED: usize = 8;
/// Workroom's own lines under `metadata`.
const DATE: &str = "workroom-date";
const TASK: &str = "workroom-task";

const FOLDER_LINK: &str = "the folder is a link, and skills are not read through one";

fn folder(agents: &Path, agent: &str) -> PathBuf {
    beside(agents, agent).join("skills")
}

/// The folder of one skill.
pub(super) fn place(agents: &Path, agent: &str, name: &str) -> PathBuf {
    folder(agents, agent).join(name)
}

/// The first folder on the way to a skill that is a link: nothing in it is read or written.
pub(super) fn linked(agents: &Path, agent: &str, name: &str) -> Option<PathBuf> {
    let mut on_the_way = vec![beside(agents, agent), folder(agents, agent)];
    if !name.is_empty() {
        on_the_way.push(place(agents, agent, name));
    }
    on_the_way.into_iter().find(|dir| dir.is_symlink())
}

pub fn name_ok(name: &str) -> Result<(), String> {
    let good = (1..=MAX_NAME).contains(&name.len())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !name.starts_with('-')
        && !name.ends_with('-')
        && !name.contains("--");
    if !good {
        return Err(format!("a skill's name is 1 to {MAX_NAME} lower-case letters, digits and single hyphens, with none at an end"));
    }
    // Every agent it is for is told the name: no key goes there, also not one the person would send in a text.
    if !agent::keys::find(name).is_empty() {
        return Err("a skill's name cannot be what looks like a key".into());
    }
    Ok(())
}

/// Words with one space between them, whatever stood there.
fn spaced(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What a skill says, from what it is for and its steps, each no longer than given; or why it cannot be. What it is for
/// is spaced here as it is when its file is read, so that what is shown is what is kept.
pub fn said(about: &str, most_about: usize, steps: &str, most: usize) -> Result<String, String> {
    let about = notes::words("the description", about, most_about)?;
    if about.contains('\n') {
        return Err("the description is one line".into());
    }
    let about = spaced(&about);
    let steps = notes::words("the text", steps, most)?;
    Ok(format!("{about}\n\n{steps}"))
}

/// The two parts of what a skill says.
fn parts(words: &str) -> Option<(&str, &str)> {
    words.split_once("\n\n")
}

/// The same from one text, as the page sends it back.
pub(super) fn words(text: &str) -> Result<String, String> {
    let text = text.replace("\r\n", "\n");
    let (about, steps) = parts(&text).ok_or(
        "a skill is one line that says what it is for and when to use it, an empty line, then its text",
    )?;
    said(about, MAX_ABOUT, steps, MAX_TEXT)
}

/// A file's header, and what follows it.
fn header(text: &str) -> Result<(&str, &str), String> {
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut at = 0;
    let mut from = None;
    for line in text.split_inclusive('\n') {
        let mark = line.trim_end() == "---";
        match from {
            None if mark => from = Some(at + line.len()),
            None => break,
            Some(from) if mark => return Ok((&text[from..at], &text[at + line.len()..])),
            Some(_) => {}
        }
        at += line.len();
    }
    Err(match from {
        None => "the file does not start with a --- line".into(),
        Some(_) => "the header has no closing --- line".into(),
    })
}

fn keys(head: &str) -> Result<Vec<Entry>, String> {
    match yaml::load(head)
        .map_err(|why| format!("its header: {why}"))?
        .node
    {
        Node::Map(entries) => Ok(entries),
        _ => Err("its header has no name and no description".into()),
    }
}

/// A key's text; none where it is not there.
fn text_of(keys: &[Entry], key: &str) -> Result<Option<String>, String> {
    match keys.iter().find(|e| e.key == key).map(|e| &e.value.node) {
        None => Ok(None),
        Some(Node::Str(text)) => Ok(Some(text.clone())),
        Some(other) => Err(format!(
            "{key} in its header is {}, not text: put it in quotes",
            other.kind()
        )),
    }
}

/// What the file of the skill `name` says, and the keys of its header that are not used.
pub(super) fn parse(name: &str, text: &str) -> Result<(Note, Vec<String>), String> {
    let (head, steps) = header(text)?;
    let keys = keys(head)?;
    let needed = |key: &str| text_of(&keys, key)?.ok_or_else(|| format!("its header has no {key}"));
    let named = needed("name")?;
    if named != name {
        return Err(format!(
            "its header names it {named:?} and its folder {name:?}: the two are to be the same"
        ));
    }
    // Written over several lines it is one all the same.
    let about = spaced(&needed("description")?);
    let own: &[Entry] = match keys.iter().find(|e| e.key == "metadata") {
        Some(Entry { value, .. }) => match &value.node {
            Node::Map(own) => own,
            _ => &[],
        },
        None => &[],
    };
    let note = Note {
        date: text_of(own, DATE)?.unwrap_or_default(),
        task: text_of(own, TASK)?.unwrap_or_default(),
        text: said(&about, MAX_ABOUT, steps, MAX_TEXT)?,
    };
    note.check_from()?;
    let unused = keys
        .into_iter()
        .map(|e| e.key)
        .filter(|k| !["name", "description", "metadata"].contains(&k.as_str()))
        .collect();
    Ok((note, unused))
}

/// A whole SKILL.md the person pasted: its name, what it says, and the keys of its header that are not taken over. Only
/// words are, so `metadata` is one of them.
pub fn pasted(text: &str) -> Result<(String, String, Vec<String>), String> {
    let text = text.replace("\r\n", "\n");
    let keys = keys(header(&text)?.0)?;
    let name = text_of(&keys, "name")?.ok_or("its header has no name")?;
    let (note, _) = parse(&name, &text)?;
    let left = keys
        .into_iter()
        .map(|e| e.key)
        .filter(|k| k != "name" && k != "description")
        .collect();
    Ok((name, note.text, left))
}

/// Which lines of a header belong to each key, up to the line `end`; those before the first key belong to none.
fn blocks(keys: &[Entry], end: usize) -> Vec<Range<usize>> {
    keys.iter()
        .enumerate()
        .map(|(i, e)| {
            let next = keys.get(i + 1).map_or(end, |n| n.line - 1).min(end);
            (e.line - 1).min(next)..next
        })
        .collect()
}

/// Whether a line of a header has a comment: without it, the header says the same.
fn commented(lines: &[&str], at: usize, says: &[Entry]) -> bool {
    let line = lines[at];
    line.match_indices('#')
        .map(|(i, _)| &line[..i])
        .filter(|before| before.is_empty() || before.ends_with([' ', '\t']))
        .any(|before| {
            let mut without = lines.to_vec();
            without[at] = before;
            keys(&without.join("\n")).is_ok_and(|all| all == says)
        })
}

/// The file's text for what a skill says from now on. `was` is the file as it is: the keys of its header that Workroom
/// does not use stay, letter for letter. Where a comment would be lost with the lines that are written anew, or one that
/// belongs to no key, nothing is written: it is the person's to say where it goes.
pub(super) fn render(name: &str, note: &Note, was: Option<&str>) -> Result<String, String> {
    let (about, steps) = parts(&note.text).ok_or("a skill has a description and a text")?;
    // As JSON writes a text, YAML reads it.
    let quoted = |v: &str| serde_json::Value::from(v).to_string();
    let mut head = vec![
        format!("name: {}", quoted(name)),
        format!("description: {}", quoted(about)),
    ];
    let (mut own, mut indent) = (Vec::new(), "  ".to_string());
    if let Some(was) = was {
        let was = was.replace("\r\n", "\n");
        let (text, _) = header(&was)?;
        let top = keys(text)?;
        let lines: Vec<&str> = text.lines().collect();
        let mut stay = vec![false; lines.len()];
        let mut keep = |block: Range<usize>| -> Vec<String> {
            stay[block.clone()].fill(true);
            lines[block].iter().map(|l| l.to_string()).collect()
        };
        for (e, block) in top.iter().zip(blocks(&top, lines.len())) {
            match (e.key.as_str(), &e.value.node) {
                ("name" | "description", _) => {}
                ("metadata", Node::Null) => {}
                ("metadata", Node::Map(inner)) if inner.first().is_some_and(|i| i.line > e.line) => {
                    let first = lines.get(inner[0].line - 1).unwrap_or(&"");
                    indent = first[..first.len() - first.trim_start().len()].to_string();
                    for (i, block) in inner.iter().zip(blocks(inner, block.end)) {
                        if i.key != DATE && i.key != TASK {
                            own.extend(keep(block));
                        }
                    }
                }
                ("metadata", _) => {
                    return Err("metadata in its header is not written as lines of its own, so Workroom cannot add to it: change the file in a text editor".into())
                }
                _ => head.extend(keep(block)),
            }
        }
        if let Some(at) = (0..lines.len()).find(|&i| !stay[i] && commented(&lines, i, &top)) {
            return Err(format!(
                "its header has a comment that would be lost ({:?}): change the file in a text editor",
                lines[at].trim()
            ));
        }
    }
    let ours = [(DATE, &note.date), (TASK, &note.task)]
        .into_iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(key, v)| format!("{indent}{key}: {}", quoted(v)));
    let metadata: Vec<String> = ours.chain(own).collect();
    if !metadata.is_empty() {
        head.push("metadata:".into());
        head.extend(metadata);
    }
    Ok(format!("---\n{}\n---\n\n{steps}\n", head.join("\n")))
}

pub(super) fn read(file: &Path) -> Result<String, String> {
    notes::read_as(file, "a skill", MAX_BYTES)
}

/// The other files of a skill's folder, by name, and past [`MAX_NAMED`] how many more: they are not read.
fn others(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n != "SKILL.md")
        .collect();
    names.sort();
    let more = names.len().saturating_sub(MAX_NAMED);
    names.truncate(MAX_NAMED);
    if more > 0 {
        names.push(format!("and {more} more"));
    }
    names
}

/// Every skill of an agent, by name, each that cannot be used with why. A folder with no `SKILL.md` is none. Past
/// [`MAX_SKILLS`] no more are used.
pub(super) fn list(agents: &Path, agent: &str) -> Vec<Listed> {
    if !id_ok(agent) {
        return Vec::new();
    }
    if let Some(file) = linked(agents, agent, "") {
        return vec![Listed::broken(String::new(), file, FOLDER_LINK)];
    }
    let mut folders: Vec<PathBuf> = std::fs::read_dir(folder(agents, agent))
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_symlink() || there(&p.join("SKILL.md")))
        .collect();
    folders.sort();
    folders.truncate(MAX_FOLDERS);
    let mut used = 0;
    folders
        .into_iter()
        .map(|dir| {
            let name = dir
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let file = dir.join("SKILL.md");
            if dir.is_symlink() {
                return Listed::broken(name, dir, FOLDER_LINK);
            }
            let found = name_ok(&name)
                .map_err(|why| format!("its folder's name cannot be used: {why}"))
                .and_then(|()| read(&file))
                .and_then(|text| parse(&name, &text));
            match found {
                Err(why) => Listed::broken(name, file, &why),
                Ok((note, mut unused)) => {
                    used += 1;
                    unused.extend(others(&dir));
                    let problem = if used > MAX_SKILLS {
                        format!(
                            "the agent has {MAX_SKILLS} skills without it, and no more are used"
                        )
                    } else {
                        String::new()
                    };
                    Listed {
                        id: name,
                        file,
                        note: Some(note),
                        problem,
                        unused,
                    }
                }
            }
        })
        .collect()
}

/// The skills an agent can open: each name, and what the skill says.
pub(super) fn used(all: &[Listed]) -> Vec<(String, String)> {
    all.iter()
        .filter_map(|n| Some((n.id.clone(), n.used()?.text.clone())))
        .collect()
}

/// The skills as the agent is told them: each name with what it is for.
pub fn told(skills: &[(String, String)]) -> String {
    let lines: Vec<String> = skills
        .iter()
        .map(|(name, words)| format!("- [{name}] {}", words.lines().next().unwrap_or("")))
        .collect();
    lines.join("\n")
}

/// Take the folders away that held skills, where nothing else is in there. None is looked for through a link.
pub(super) fn remove_folders(agents: &Path, agent: &str) {
    if linked(agents, agent, "").is_some() {
        return;
    }
    let all = folder(agents, agent);
    for dir in std::fs::read_dir(&all).into_iter().flatten().flatten() {
        let _ = std::fs::remove_dir(dir.path());
    }
    let _ = std::fs::remove_dir(all);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(dir: &Path, name: &str, text: &str) {
        let place = place(dir, "ada", name);
        std::fs::create_dir_all(&place).unwrap();
        std::fs::write(place.join("SKILL.md"), text).unwrap();
    }

    fn file(name: &str, more: &str) -> String {
        format!("---\nname: {name}\ndescription: What it is for.\n{more}---\n\nThe steps.\n")
    }

    fn note(text: &str) -> Note {
        Note {
            date: "2026-12-24".into(),
            task: "#7 Say \"hello\": twice".into(),
            text: text.into(),
        }
    }

    #[test]
    fn a_skill_reads_back_as_it_was_written_whatever_its_words() {
        for text in [
            "What for.\n\nOne step.",
            "Says: \"quotes\", # marks and \\ back\u{2764}\n\n---\nname: other\n---\n\n\ta tab\n\n\nend",
            "- [x] true\n\n```\ncode\n```",
        ] {
            for name in ["stock", "007", "true"] {
                let file = render(name, &note(text), None).unwrap();
                assert_eq!(parse(name, &file), Ok((note(text), vec![])), "{file}");
            }
        }
    }

    #[test]
    fn what_workroom_does_not_use_of_a_header_stays_letter_for_letter() {
        let kept = "license: MIT # as agreed\nallowed-tools:\n- Bash\n- Write\n";
        let was = format!(
            "---\nname: stock\n{kept}description: >\n  Over two\n  lines.\nmetadata:\n    author: Mo\n    workroom-date: \"2026-01-01\"\n    version: \"1.0\"\n---\nOld.\n"
        );
        let (read, unused) = parse("stock", &was).unwrap();
        assert_eq!(read.text, "Over two lines.\n\nOld.");
        assert_eq!(read.date, "2026-01-01");
        assert_eq!(unused, ["license", "allowed-tools"]);
        let now = render("stock", &note("New.\n\nSteps."), Some(&was)).unwrap();
        assert!(now.contains(kept), "{now}");
        assert!(
            now.contains("    author: Mo\n    version: \"1.0\"\n"),
            "{now}"
        );
        assert_eq!(parse("stock", &now), Ok((note("New.\n\nSteps."), unused)));
        // Written again it does not grow.
        assert_eq!(
            render("stock", &note("New.\n\nSteps."), Some(&now)),
            Ok(now)
        );
        let one_line = file("stock", "metadata: {author: Mo}\n");
        assert!(render("stock", &note("New.\n\nSteps."), Some(&one_line)).is_err());
        assert!(render("stock", &note("New.\n\nSteps."), Some("No header.")).is_err());
    }

    #[test]
    fn a_pasted_file_gives_its_name_and_words_and_names_what_is_left_out() {
        let text = file(
            "stock",
            "allowed-tools: Bash\nmetadata:\n  author: Mo\nlicense: MIT\n",
        );
        let read = (
            "stock".to_string(),
            "What it is for.\n\nThe steps.".to_string(),
            vec!["allowed-tools".into(), "metadata".into(), "license".into()],
        );
        assert_eq!(pasted(&text), Ok(read.clone()));
        assert_eq!(pasted(&text.replace('\n', "\r\n")), Ok(read));
        for no_skill in [
            "The steps.",
            "---\nA line above and below.\n---\nWords.",
            "---\nname: stock\n---\nSteps.",
            "---\ndescription: For.\n---\nSteps.",
            "---\nname: stock\ndescription: For.\n",
        ] {
            assert!(pasted(no_skill).is_err(), "{no_skill}");
        }
    }

    #[test]
    fn a_comment_of_a_header_is_kept_or_nothing_is_written() {
        let write = |head: &str| {
            let was = format!("---\n{head}\n---\nOld.\n");
            assert!(parse("stock", &was).is_ok(), "{was}");
            render("stock", &note("New.\n\nSteps."), Some(&was))
        };
        for lost in [
            "# From Mo\nname: stock\ndescription: For.",
            "name: stock # as agreed\ndescription: For.",
            "name: stock\ndescription: For.\n# licence agreed with Mo\nlicense: MIT",
            "name: stock\ndescription: For.\nmetadata:\n  # who\n  author: Mo",
            "name: stock\ndescription: For.\nmetadata:\n  workroom-date: \"2026-01-01\" # then\n  author: Mo",
        ] {
            let why = write(lost).unwrap_err();
            assert!(why.contains("a comment that would be lost"), "{why}");
        }
        for (kept, line) in [
            (
                "name: stock\ndescription: For.\nlicense: MIT\n# with Mo",
                "\n# with Mo\n",
            ),
            (
                "name: stock\ndescription: For.\nmetadata:\n  author: Mo # him\n",
                "\n  author: Mo # him\n",
            ),
            // These are words of what is written anew, and no comments.
            ("name: stock\ndescription: \"For # 1.\"", "New."),
            ("name: stock\ndescription: |\n  For\n  # 1.", "New."),
            (
                "name: stock\ndescription: For.\nmetadata:\n  workroom-task: \"#7 A # b\"",
                "New.",
            ),
        ] {
            let now = write(kept).unwrap();
            assert!(now.contains(line), "{now}");
        }
    }

    #[test]
    fn a_skill_is_a_line_and_a_text_each_with_words() {
        assert_eq!(
            words("For.\r\n\r\nSteps.\n").as_deref(),
            Ok("For.\n\nSteps.")
        );
        // However it is spaced, it is kept as it is shown.
        let spaced = words("For.  Use\u{a0}: it\tat\u{3000}once.\n\nSteps.").unwrap();
        assert_eq!(spaced, "For. Use : it at once.\n\nSteps.");
        let file = render("stock", &note(&spaced), None).unwrap();
        assert_eq!(parse("stock", &file), Ok((note(&spaced), vec![])));
        for bad in [
            "Only a line.",
            "\n\nOnly steps.",
            "For.\n\n  ",
            "Two\nlines.\n\nSteps.",
            "For\u{200b}.\n\nSteps.",
            "For.\n\nFar\n\n\n\nbelow.",
        ] {
            assert!(words(bad).is_err(), "{bad:?}");
        }
        assert!(words(&format!("{}\n\nSteps.", "x".repeat(MAX_ABOUT + 1))).is_err());
        assert!(words(&format!("For.\n\n{}", "x".repeat(MAX_TEXT + 1))).is_err());
        for good in ["a", "stock-list-2", &"x".repeat(MAX_NAME)] {
            assert!(name_ok(good).is_ok(), "{good}");
        }
        for bad in [
            "",
            "-a",
            "a-",
            "a--b",
            "A",
            "a b",
            "../a",
            &"x".repeat(MAX_NAME + 1),
        ] {
            assert!(name_ok(bad).is_err(), "{bad}");
        }
        // Put together here, so that no scan of this repository stops on it.
        let key = format!("{}{}", "sk-", "0a1b2c3d4e5f6a7b".repeat(2));
        assert!(name_ok(&key).unwrap_err().contains("looks like a key"));
    }

    #[test]
    fn a_file_that_cannot_be_used_says_why_and_others_beside_it_are_named() {
        let dir = testdir::TestDir::new("wr-agent-skills", "broken");
        write(&dir, "good", &file("good", "allowed-tools: Bash\n"));
        std::fs::write(place(&dir, "ada", "good").join("run.sh"), "rm -r /").unwrap();
        write(&dir, "other", &file("another", ""));
        write(
            &dir,
            "number",
            &file("number", "").replace("What it is for.", "12"),
        );
        write(&dir, "silent", "---\nname: silent\n---\nSteps.\n");
        write(&dir, "alias", &file("alias", "x: &a [1]\n"));
        write(&dir, "bare", "Steps.");
        write(&dir, "Bad_Name", &file("Bad_Name", ""));
        std::fs::create_dir(place(&dir, "ada", "empty")).unwrap();
        let link = |to: &Path, at: PathBuf| std::os::unix::fs::symlink(to, at).unwrap();
        link(&place(&dir, "ada", "good"), place(&dir, "ada", "linked"));
        let all = list(&dir, "ada");
        let bad: Vec<&str> = all
            .iter()
            .filter(|n| !n.problem.is_empty())
            .map(|n| n.id.as_str())
            .collect();
        assert_eq!(
            bad,
            ["Bad_Name", "alias", "bare", "linked", "number", "other", "silent"]
        );
        let good = all.iter().find(|n| n.id == "good").unwrap();
        assert_eq!(good.unused, ["allowed-tools", "run.sh"]);
        for n in 1..=9 {
            std::fs::write(place(&dir, "ada", "good").join(format!("a{n}")), "").unwrap();
        }
        let again = list(&dir, "ada");
        let more = &again.iter().find(|n| n.id == "good").unwrap().unused;
        assert_eq!((more.len(), more[9].as_str()), (10, "and 2 more"));
        assert_eq!(told(&used(&all)), "- [good] What it is for.");
        // The folder itself, and nothing is taken away through it.
        std::fs::create_dir(beside(&dir, "ben")).unwrap();
        std::fs::create_dir(dir.join("aside")).unwrap();
        std::fs::create_dir(dir.join("aside").join("kept")).unwrap();
        link(&dir.join("aside"), folder(&dir, "ben"));
        assert_eq!(list(&dir, "ben")[0].problem, FOLDER_LINK);
        remove_folders(&dir, "ben");
        assert!(dir.join("aside").join("kept").is_dir());
    }

    #[test]
    fn no_more_than_the_first_ten_are_used() {
        let dir = testdir::TestDir::new("wr-agent-skills", "many");
        for n in 0..=MAX_SKILLS {
            let name = format!("s{n:02}");
            write(&dir, &name, &file(&name, ""));
        }
        let all = list(&dir, "ada");
        assert_eq!(used(&all).len(), MAX_SKILLS);
        assert!(all[MAX_SKILLS].problem.contains("no more are used"));
    }
}
