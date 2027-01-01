//! What of a project's package lists is asked of the package index: names and versions, and nothing else. A list is
//! the project's words, and pip takes more from one than names: a folder or an address to build from, an index to ask
//! instead, a variable of the environment to fill in. So pip is never given the project's file. Workroom reads it,
//! and writes one of its own that holds only the lines it knows in full; every other line is left out and named.
//!
//! Area: Project setup.

use std::collections::HashSet;
use std::path::{Component, Path};

use crate::engine::project_files::read_inside;

/// How many files one list may bring in (`-r`, `-c`).
const MOST_FILES: usize = 50;
/// How many lines left out are named, and how much of each.
const NAMED: usize = 5;
const NAMED_LENGTH: usize = 80;
/// The ends of names pip takes for a file to install from, where one is there.
const ARCHIVES: [&str; 12] = [
    ".whl",
    ".zip",
    ".tar",
    ".tar.gz",
    ".tgz",
    ".tar.bz2",
    ".tbz",
    ".tar.xz",
    ".txz",
    ".tar.lz",
    ".tlz",
    ".tar.lzma",
];

/// A list as Workroom gives it to pip.
#[derive(Debug, Default, PartialEq)]
pub(super) struct Asked {
    /// The packages, a line each.
    pub wanted: Vec<String>,
    /// The versions a list holds others to (`-c`), a line each.
    pub held: Vec<String>,
    /// The lines left out, as written.
    pub left: Vec<String>,
    /// The package indexes the list names in place of the one pip is set to use (`--index-url`); empty for none at
    /// all (`--no-index`).
    pub indexes: Vec<String>,
}

impl Asked {
    /// The lines left out of `list`, in a sentence; `None` when there are none.
    pub fn left_words(&self, list: &str) -> Option<String> {
        if self.left.is_empty() {
            return None;
        }
        let named: Vec<String> = self
            .left
            .iter()
            .take(NAMED)
            .map(|l| format!("\u{201c}{}\u{201d}", shown(l)))
            .collect();
        let more = match self.left.len().saturating_sub(NAMED) {
            0 => String::new(),
            n => format!(" and {n} more"),
        };
        Some(format!(
            "From {list}: {}{more}. Workroom downloads only packages given by name from the package index this \
             computer's pip is set to use.",
            named.join(", ")
        ))
    }
}

/// A line of a list as it is shown and kept in the record: with no sign-in of an address, and what does not show
/// written out.
fn shown(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some((before, address)) = rest.split_once("://") {
        let end = address
            .find(|c: char| c == '/' || c.is_whitespace())
            .unwrap_or(address.len());
        let host = address[..end].rfind('@').map_or(0, |at| at + 1);
        out.push_str(before);
        out.push_str("://");
        rest = &address[host..];
    }
    out.push_str(rest);
    crate::words::clip(&crate::agent_files::notes::written_out(&out), NAMED_LENGTH)
}

/// Why nothing of `list` is asked for, when it names `index` in place of the index pip is set to use.
pub(super) fn other_index(list: &str, index: &str) -> String {
    if index.is_empty() {
        return format!(
            "{list} (it says to ask no package index, so there is nowhere to download from)."
        );
    }
    format!(
        "{list} (it names a package index of its own, {}, and Workroom asks only the one this computer's pip is set \
         to use. If you trust that index, make it pip's own with `pip config set global.index-url ADDRESS`, then \
         download).",
        shown(index)
    )
}

/// The text of the project's own file `rel`: a plain file in the project's folder (`root`, a real path), also where a
/// link in the project leads to another file of it.
pub(super) fn text_of(root: &Path, rel: &str) -> Option<String> {
    let bytes = read_inside(root, &root.join(rel).canonicalize().ok()?).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// What is asked of the index for the project's list `list`, with the lists it brings in.
pub(super) fn asked_of(root: &Path, list: &str) -> Option<Asked> {
    let mut out = Asked::default();
    let mut seen = HashSet::from([(list.to_string(), false)]);
    let text = text_of(root, list)?;
    take(root, list, &text, false, &mut seen, &mut out);
    Some(out)
}

/// What is asked of the index for a list a program wrote (`uv export`), which brings in no other.
pub(super) fn asked_of_text(text: &str) -> Asked {
    let mut out = Asked::default();
    for line in lines_of(text) {
        match requirement(&line) {
            Some(r) => out.wanted.push(r),
            None => out.left.push(line),
        }
    }
    out
}

/// Read the list `list` (`text`) into `out`: as packages, or `held` as versions others are held to.
fn take(
    root: &Path,
    list: &str,
    text: &str,
    held: bool,
    seen: &mut HashSet<(String, bool)>,
    out: &mut Asked,
) {
    for line in lines_of(text) {
        if let Some(r) = requirement(&line) {
            if held { &mut out.held } else { &mut out.wanted }.push(r);
            continue;
        }
        match line.as_str() {
            // Which of the index's files pip may take; each is as strict as none, or stricter.
            "--require-hashes" | "--pre" | "--prefer-binary" => {
                out.wanted.push(line);
                continue;
            }
            "--no-index" => {
                out.indexes.push(String::new());
                continue;
            }
            // Workroom asks for that anyway.
            l if l.starts_with("--only-binary") => continue,
            _ => {}
        }
        if let Some(index) = after(&line, &["--index-url", "-i"]) {
            out.indexes.push(plain_index(index));
            continue;
        }
        let Some((constraint, name)) = brings_in(&line) else {
            out.left.push(line);
            continue;
        };
        let Some(next) = beside(list, name) else {
            out.left.push(line);
            continue;
        };
        let held = held || constraint;
        if seen.contains(&(next.clone(), held)) {
            continue;
        }
        let text = (seen.len() < MOST_FILES)
            .then(|| text_of(root, &next))
            .flatten();
        let Some(text) = text else {
            out.left.push(line);
            continue;
        };
        seen.insert((next.clone(), held));
        take(root, &next, &text, held, seen, out);
    }
}

/// The lines of a list as pip reads them: a line that ends with `\` goes on in the next, and a comment is no part.
fn lines_of(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut whole = String::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        let comment = line.trim_start().starts_with('#');
        match line.strip_suffix('\\') {
            Some(start) if !comment => {
                whole.push_str(start);
                whole.push(' ');
                continue;
            }
            _ => {}
        }
        if !comment {
            whole.push_str(line);
        }
        out.push(std::mem::take(&mut whole));
    }
    out.push(whole);
    out.iter()
        .map(|l| {
            let end = l
                .char_indices()
                .find(|(i, c)| *c == '#' && l[..*i].ends_with([' ', '\t']))
                .map_or(l.len(), |(i, _)| i);
            l[..end].trim().to_string()
        })
        .filter(|l| !l.is_empty())
        .collect()
}

/// The other list a line brings in, and whether only to hold versions (`-c`).
fn brings_in(line: &str) -> Option<(bool, &str)> {
    after(line, &["--requirement", "-r"])
        .map(|name| (false, name))
        .or_else(|| after(line, &["--constraint", "-c"]).map(|name| (true, name)))
}

/// What a line gives the option it begins with, where that is one of `options`.
fn after<'a>(line: &'a str, options: &[&str]) -> Option<&'a str> {
    let rest = options.iter().find_map(|o| line.strip_prefix(o))?;
    let value = rest.trim_start_matches([' ', '\t', '=']);
    (!value.is_empty()).then_some(value)
}

/// An index's address as two are compared.
pub(super) fn plain_index(address: &str) -> String {
    address.trim().trim_end_matches('/').to_string()
}

/// The place in the project of the file `name`, as the list `list` names it; `None` when it leads out of the project.
fn beside(list: &str, name: &str) -> Option<String> {
    let mut parts: Vec<&str> = list.split('/').collect();
    parts.pop();
    for part in Path::new(name).components() {
        match part {
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop()?;
            }
            Component::Normal(p) => parts.push(p.to_str()?),
            _ => return None,
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// A line that asks for a package by its name (`NAME[EXTRA] >=1,<2 ; MARKER --hash=sha256:...`), written anew; `None`
/// for anything else. Every character is one of a short list, so that no address, folder, option or `${VARIABLE}`
/// passes.
pub(super) fn requirement(line: &str) -> Option<String> {
    let mut words = line.split_ascii_whitespace().peekable();
    let mut head: Vec<&str> = Vec::new();
    while let Some(w) = words.next_if(|w| !w.starts_with("--hash")) {
        head.push(w);
    }
    let mut hashes = Vec::new();
    while let Some(w) = words.next() {
        let hash = match w.strip_prefix("--hash")? {
            "" => words.next()?,
            given => given.strip_prefix('=')?,
        };
        let (kind, sum) = hash.split_once(':')?;
        let known = matches!(kind, "sha256" | "sha384" | "sha512");
        if !known || sum.is_empty() || !sum.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        hashes.push(format!(" --hash={kind}:{sum}"));
    }
    let head = head.join(" ");
    // Also a character that ends a line for pip and not for Workroom.
    if !head.bytes().all(|b| (b' '..=b'~').contains(&b)) {
        return None;
    }
    let (what, marker) = match head.split_once(';') {
        Some((w, m)) => (w.trim(), Some(m.trim())),
        None => (head.as_str(), None),
    };
    let plain = |c: char| c.is_ascii_alphanumeric() || "-_.".contains(c);
    let end = what.find(|c| !plain(c)).unwrap_or(what.len());
    let (name, rest) = what.split_at(end);
    let edge = |c: Option<char>| c.is_some_and(|c| c.is_ascii_alphanumeric());
    if !edge(name.chars().next()) || !edge(name.chars().last()) {
        return None;
    }
    let archive = |t: &str| {
        let t = t.to_ascii_lowercase();
        ARCHIVES.iter().any(|e| t.ends_with(e))
    };
    if archive(name) || archive(what) {
        return None;
    }
    let rest = rest.trim_start();
    let (extras, version) = match rest.strip_prefix('[') {
        Some(r) => r.split_once(']')?,
        None => ("", rest),
    };
    let version = version.trim();
    let version_ok = version.is_empty()
        || (version.starts_with(['<', '>', '=', '!', '~', '('])
            && version
                .chars()
                .all(|c| plain(c) || " ,<>=!~*+()".contains(c)));
    let extras_ok = extras.chars().all(|c| plain(c) || " ,".contains(c));
    let marker_ok = marker.is_none_or(|m| {
        !m.is_empty() && m.chars().all(|c| plain(c) || " ,<>=!~*+()'\"".contains(c))
    });
    // No word of it is an option: pip reads those wherever a line has them.
    let options = head.split(' ').any(|w| w.starts_with('-'));
    (version_ok && extras_ok && marker_ok && !options).then(|| format!("{head}{}", hashes.concat()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_package_by_name_is_asked_for_as_written() {
        let sum = "0".repeat(64);
        for line in [
            "six",
            "six==1.16.0",
            "Demo_Pkg >=0.1,<1",
            "zope.interface ~= 5.0",
            "uvicorn[standard, http2]==0.30",
            "torch==2.4.0+cpu",
            "x (>=1.0)",
            "pywin32==306 ; sys_platform == \"win32\" and python_version >= '3.9'",
        ] {
            assert_eq!(requirement(line).as_deref(), Some(line));
            let hashed = format!("{line} --hash=sha256:{sum} --hash=sha512:{sum}");
            assert_eq!(requirement(&hashed), Some(hashed));
        }
        assert_eq!(
            requirement(&format!("six==1  \t--hash sha256:{sum}")),
            Some(format!("six==1 --hash=sha256:{sum}"))
        );
    }

    #[test]
    fn whatever_is_no_package_by_name_is_refused() {
        for line in [
            "./evil",
            "../evil",
            "evil/",
            "/evil",
            ".",
            "-e .",
            "-e ./evil",
            "--editable=.",
            "evil @ file:///evil",
            "evil@https://example.com/evil.zip",
            "https://example.com/evil.zip",
            "git+https://example.com/evil",
            "evil-1.0.tar.gz",
            "evil-1.0-py3-none-any.whl",
            "EVIL.ZIP",
            "evil.zip[x]",
            "--index-url https://example.com/${HOME}/",
            "--no-binary :all:",
            "--find-links .",
            "six==${HOME}",
            "six --no-binary=:all:",
            "six==1 --config-settings=a=b",
            "six==1 --hash=sha256:00 --no-binary=six",
            "six==1 --hash=sha256:${HOME}",
            "six==1 --hash=md5:00",
            "six==1 --hashes",
            "six==1 -r other.txt",
            "six ; os_name == '$HOME'",
            "six ;",
            "six one",
            "six\u{a0}==1",
            "six\u{b}==1",
            "six ;\u{b}--no-binary=x",
            "six ; os_name == 'x'\u{1c}--no-binary=x",
            "x==1.zip",
            "",
        ] {
            assert_eq!(requirement(line), None, "{line:?}");
        }
    }

    #[test]
    fn a_list_is_read_as_pip_reads_it() {
        let text = "\u{feff}# head \\\nsix==1 \\\r\n    --hash=sha256:ab  # why\n\na#b\n  two\\\n# not part\nthree";
        assert_eq!(
            lines_of(text),
            ["six==1      --hash=sha256:ab", "a#b", "two", "three"]
        );
    }

    #[test]
    fn a_list_brings_in_lists_of_the_project_and_none_from_outside() {
        let dir = testdir::TestDir::new("workroom", "package-lists");
        let top = dir.path();
        let root = top.join("project");
        std::fs::create_dir_all(root.join("requirements")).unwrap();
        let put = |name: &str, text: &str| std::fs::write(root.join(name), text).unwrap();
        std::fs::write(top.join("outside.txt"), "secret-words\n").unwrap();
        std::os::unix::fs::symlink(top.join("outside.txt"), root.join("link.txt")).unwrap();
        put(
            "requirements.txt",
            "-r requirements/base.txt\n-c=held.txt\n-r ../outside.txt\n-r link.txt\n-r /etc/hostname\n\
             --requirement gone.txt\n--pre\n--only-binary=:all:\n./evil\nsix\n-r inner.txt\n",
        );
        put(
            "requirements/base.txt",
            "-r ../requirements.txt\n-c more.txt\n-r ./more.txt\none==1\n",
        );
        put("requirements/more.txt", "two==2\n");
        put("held.txt", "six==1.16.0\n-r requirements/held.txt\n");
        put("requirements/held.txt", "three==3\n");
        std::os::unix::fs::symlink("requirements/inner.txt", root.join("inner.txt")).unwrap();
        put(
            "requirements/inner.txt",
            "-i https://one.example/simple/\n--no-index\nfour\n",
        );
        let asked = asked_of(&root, "requirements.txt").unwrap();
        assert_eq!(asked.wanted, ["two==2", "one==1", "--pre", "six", "four"]);
        assert_eq!(asked.indexes, ["https://one.example/simple", ""]);
        assert_eq!(asked.held, ["two==2", "six==1.16.0", "three==3"]);
        assert_eq!(
            asked.left,
            [
                "-r ../outside.txt",
                "-r link.txt",
                "-r /etc/hostname",
                "--requirement gone.txt",
                "./evil"
            ]
        );
    }

    #[test]
    fn the_lines_left_out_are_named_and_what_does_not_show_is_written_out() {
        assert_eq!(asked_of_text("six\n").left_words("a.txt"), None);
        let said = asked_of_text("./a\u{202e}b\n./2\n./3\n./4\n./5\n./6\n./7\n")
            .left_words("a.txt")
            .unwrap();
        assert!(
            said.starts_with("From a.txt: \u{201c}./a<U+202E>b\u{201d}, "),
            "{said}"
        );
        assert!(
            said.contains("./5\u{201d} and 2 more. ") && !said.contains("./6"),
            "{said}"
        );
    }

    #[test]
    fn a_sign_in_in_an_address_is_not_shown() {
        let line = "--extra-index-url https://me:tok3n@host.example/simple a://b@c/d@e";
        assert_eq!(
            shown(line),
            "--extra-index-url https://host.example/simple a://c/d@e"
        );
        assert!(!other_index("a.txt", "https://me:tok3n@host.example").contains("tok3n"));
        assert!(other_index("a.txt", "").contains("no package index"));
    }
}
