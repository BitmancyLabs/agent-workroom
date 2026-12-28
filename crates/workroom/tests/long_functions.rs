//! No function grows past a length that is read in one sitting, and those that did already grow no further.
//!
//! Code gets tangled a few lines at a time: each change adds one more case to the function that has the others, and none
//! of these changes is wrong by itself. So the length is held here, by a test, and not left to each writer's care.
//! `LONGEST` is no measure of good code. It is where a second look is due: a function past it nearly always does several
//! things one after another, and each of them can have a name.
//!
//! `long_functions.txt` holds the functions that were longer when this test was made, a line for each: its file, its name
//! and how long it may be at most. The number only falls. `list` in its place is for a function that is one plain case
//! after another, each on its own (a table of addresses, of columns): it may grow, as taking it apart would say nothing
//! new. The numbers are whole tens, so a line or two more in one branch does not trip another.
//!
//! There is no Rust parser here. `cargo fmt` sets a function's closing brace under the start of its first line, and that is
//! what is counted from and to, comments and empty lines among it. Tests are not looked at, nor what is in a raw string
//! (`r#"`). A plain string over several lines, one of them with a closing brace just there, would end the count too early.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Lines, from `fn` to its closing brace.
const LONGEST: usize = 100;
/// So much shorter than its line in the list, and the number is to be lowered.
const TO_SPARE: usize = 30;

const KNOWN: &str = include_str!("long_functions.txt");

/// A file's name from the root of the repository, and a function's.
type Name = (String, String);

/// The name of the function that begins on this line, if one does.
fn begins(line: &str) -> Option<&str> {
    let mut words = line.trim_start();
    if let Some(rest) = words.strip_prefix("pub") {
        words = match rest.strip_prefix('(') {
            Some(inside) => inside.split_once(')')?.1,
            None => rest,
        }
        .strip_prefix(' ')?;
    }
    while let Some(rest) = ["const ", "async ", "unsafe ", "extern \"C\" "]
        .iter()
        .find_map(|w| words.strip_prefix(w))
    {
        words = rest;
    }
    let name = words.strip_prefix("fn ")?;
    let end = name.find(|c: char| !c.is_alphanumeric() && c != '_')?;
    Some(&name[..end])
}

/// The lines of a source file, those that go on a raw string left empty.
fn without_raw_strings(source: &str) -> Vec<&str> {
    let mut inside = false;
    let line = |line| {
        let was_inside = inside;
        let ends = str::rfind(line, "\"#");
        inside = match line.rfind("r#\"") {
            Some(begins) => ends.is_none_or(|end| end < begins + 2),
            None => inside && ends.is_none(),
        };
        if was_inside {
            ""
        } else {
            line
        }
    };
    source.lines().map(line).collect()
}

/// The functions of a source file and their lengths, without its tests.
fn lengths(source: &str) -> Vec<(&str, usize)> {
    let lines = without_raw_strings(source);
    let indent = |line: &str| line.len() - line.trim_start().len();
    // The line that closes what begins on line `at`: the first that is set as far in and is its closing brace, or the end
    // of a signature that has no body.
    let closes = |at: usize| {
        let far = indent(lines[at]);
        let mut in_body = lines[at].ends_with('{');
        for (n, line) in lines.iter().enumerate().skip(at + 1) {
            if line.is_empty() || indent(line) != far {
                continue;
            }
            if line.trim_start().starts_with('}') || !in_body && line.ends_with(';') {
                return Some(n);
            }
            in_body = in_body || line.ends_with('{');
        }
        None
    };
    let mut found = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        let line = lines[at];
        let test = at > 0 && lines[at - 1].trim_start().starts_with("#[cfg(test)]");
        let module = line.contains("mod ") && line.ends_with('{');
        if test && (module || begins(line).is_some() && !line.ends_with('}')) {
            at = closes(at).unwrap_or(lines.len());
        } else if let Some(name) = begins(line) {
            let one_line = line.ends_with([';', '}']);
            let end = if one_line {
                at
            } else {
                closes(at).unwrap_or(at)
            };
            found.push((name, end - at + 1));
        }
        at += 1;
    }
    found
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Every source file under `folder` that is no test's.
fn files(folder: &Path, into: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap();
        if path.is_dir() {
            if name != "tests" {
                files(&path, into);
            }
        } else if name.ends_with(".rs") && !name.ends_with("tests.rs") {
            into.push(path);
        }
    }
}

/// Every function past [`LONGEST`]. Of two with one name in a file, the longer.
fn long_ones() -> BTreeMap<Name, usize> {
    let root = root();
    let mut all = Vec::new();
    for part in std::fs::read_dir(root.join("crates")).unwrap() {
        let source = part.unwrap().path().join("src");
        if source.is_dir() {
            files(&source, &mut all);
        }
    }
    let mut long = BTreeMap::new();
    for path in all {
        let file = path.strip_prefix(&root).unwrap().to_str().unwrap();
        let source = std::fs::read_to_string(&path).unwrap();
        for (name, lines) in lengths(&source) {
            if lines > LONGEST {
                let kept = long.entry((file.to_string(), name.to_string()));
                let kept = kept.or_insert(lines);
                *kept = lines.max(*kept);
            }
        }
    }
    long
}

/// The list: how long each may be, `None` for a plain list of cases.
fn known(list: &str) -> BTreeMap<Name, Option<usize>> {
    let line = |line: &str| {
        let [file, name, most] = line.split(' ').collect::<Vec<_>>()[..] else {
            panic!("long_functions.txt: not a file, a name and a number: {line}");
        };
        let most = (most != "list").then(|| most.parse().expect(line));
        ((file.to_string(), name.to_string()), most)
    };
    list.lines().map(line).collect()
}

/// What is wrong, a sentence for each function, with what to do about it.
fn wrong(long: &BTreeMap<Name, usize>, known: &BTreeMap<Name, Option<usize>>) -> Vec<String> {
    let mut said = Vec::new();
    for ((file, name), lines) in long {
        let of = format!("{file}: `{name}` has {lines} lines");
        match known.get(&(file.clone(), name.clone())) {
            Some(None) => {}
            Some(Some(most)) if lines > most => said.push(format!(
                "{of}, and {most} is the most it may have. Give what you add a function of its own, named for what it \
                 does, or take one of the steps that are there out into one. Don't raise the number."
            )),
            Some(Some(most)) if lines + TO_SPARE <= *most => said.push(format!(
                "{of} now: write {} in place of {most} in long_functions.txt, so that it stays so short.",
                lines.next_multiple_of(10)
            )),
            Some(Some(_)) => {}
            None => said.push(format!(
                "{of}, more than {LONGEST}. Give its steps functions of their own, each named for what it does. Don't \
                 cut it in the middle only to get under the number: a part that needs most of the other's variables \
                 is no part. Don't add it to long_functions.txt; one that was only moved or renamed takes its line there \
                 along, with the same number."
            )),
        }
    }
    for (file, name) in known.keys() {
        if !long.contains_key(&(file.clone(), name.clone())) {
            said.push(format!(
                "{file}: `{name}` is no longer than {LONGEST} lines now, or is gone: delete its line in long_functions.txt."
            ));
        }
    }
    said
}

#[test]
fn no_function_grows_past_what_is_read_in_one_sitting() {
    let said = wrong(&long_ones(), &known(KNOWN));
    assert!(said.is_empty(), "\n{}\n", said.join("\n"));
}

#[test]
fn the_list_is_sorted_and_names_each_once() {
    let names: Vec<&str> = KNOWN
        .lines()
        .map(|l| l.rsplit_once(' ').unwrap().0)
        .collect();
    let mut sorted = names.clone();
    sorted.sort_unstable();
    sorted.dedup();
    assert_eq!(names, sorted);
}

#[test]
fn a_functions_length_is_counted_and_a_tests_is_not() {
    let source = r##"
pub(super) fn one(&self) -> u8 { 1 }

impl A {
    /// Said of it.
    pub async fn two(
        &self,
        a: u8,
    ) -> u8 {
        if a > 1 {
            return 2;
        }

        a
    }

    fn three(&self);

    fn four(
        &self,
    );
}

#[cfg(test)]
mod tests {
    fn five() {
        assert!(true);
    }
}

#[cfg(test)]
fn for_a_test() {
    six();
}

const TEXT: &str = r#"
fn in_a_text() {
}
"#;

#[cfg(test)]
mod more_tests {
    const JSON: &str = r#"{
}"#;
    fn seven() {}
}

fn six() {
    seven(
        8,
    );
    eight(
        "
CREATE TABLE nine (
  ten
);
",
    );
}
"##;
    assert_eq!(
        lengths(source),
        [
            ("one", 1),
            ("two", 10),
            ("three", 1),
            ("four", 3),
            ("six", 12)
        ]
    );
}

#[test]
fn what_is_wrong_is_said_with_what_to_do() {
    let name = |n: &str| ("a.rs".to_string(), n.to_string());
    let of = |lines| BTreeMap::from([(name("f"), lines)]);
    let list = known("a.rs f 200");
    let said = |lines, list: &BTreeMap<_, _>| wrong(&of(lines), list).join("\n");

    assert_eq!(said(200, &list), "");
    assert_eq!(said(171, &list), "");
    assert!(said(201, &list).contains("200 is the most it may have"));
    assert!(said(163, &list).contains("write 170 in place of 200"));
    assert!(said(101, &known("")).contains("more than 100"));
    assert_eq!(said(9000, &known("a.rs f list")), "");
    let gone = wrong(&BTreeMap::new(), &list).join("\n");
    assert!(gone.contains("delete its line"), "{gone}");
}
