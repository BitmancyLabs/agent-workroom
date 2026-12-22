//! Finds the files of What's new in `src/news/`: the entries in no version yet at its top, and one folder for each
//! version, with its entries and a `release.json`. `build.rs` puts what this finds into the program; the tests of
//! `engine/news.rs` run it on made-up folders. What the files say is read and checked there, not here.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

/// What a version's folder says of the version: its number, date and time.
const RELEASE: &str = "release";

/// What is in the folder, in a set order: the same source makes the same program.
#[derive(Debug, Default)]
pub struct Found {
    /// Each entry: the version folder it is in (empty at the top), its file's name without `.json` (its id), its text.
    pub entries: Vec<(String, String, String)>,
    /// Each version folder: its name, and the text of its `release.json`.
    pub releases: Vec<(String, String)>,
}

/// Every entry and version under `top`, or what is wrong with how the files lie, in words that say what to do.
pub fn gather(top: &Path) -> Result<Found, String> {
    let mut found = Found::default();
    let (files, folders) = list(top)?;
    for (id, text) in files {
        if id == RELEASE {
            return Err(format!(
                "{}/release.json: it belongs in the folder of its version, not beside the folders",
                top.display()
            ));
        }
        found.entries.push((String::new(), id, text));
    }
    for folder in folders {
        let (files, inner) = list(&folder)?;
        if let Some(inner) = inner.first() {
            return Err(format!(
                "{}: a version's folder holds files only",
                inner.display()
            ));
        }
        // A folder git left behind, with nothing of ours in it.
        if files.is_empty() {
            continue;
        }
        let version = name_of(folder.file_name(), &folder)?;
        let mut release = None;
        for (id, text) in files {
            if id == RELEASE {
                release = Some(text);
            } else {
                found.entries.push((version.clone(), id, text));
            }
        }
        let release = release.ok_or_else(|| {
            format!(
                "{}: a version's folder needs a release.json with its version, date and time",
                folder.display()
            )
        })?;
        found.releases.push((version, release));
    }
    // Workroom remembers by the id what it has told, wherever the file lies: two of one name would be one entry.
    let mut seen: BTreeMap<&str, &str> = BTreeMap::new();
    for (version, id, _) in &found.entries {
        if let Some(first) = seen.insert(id, version) {
            let place = |v: &str| top.join(v).join(format!("{id}.json"));
            return Err(format!(
                "{} and {} have the same name, which is the entry's id: keep one, or give the one not merged yet \
                 another name",
                place(first).display(),
                place(version).display()
            ));
        }
    }
    Ok(found)
}

/// The `.json` files of a folder, each its name without `.json` and its text, and the folders in it, sorted.
type Listed = (Vec<(String, String)>, Vec<PathBuf>);

fn list(dir: &Path) -> Result<Listed, String> {
    let said = |e: std::io::Error| format!("{}: {e}", dir.display());
    let (mut files, mut folders) = (Vec::new(), Vec::new());
    for entry in fs::read_dir(dir).map_err(said)? {
        let path = entry.map_err(said)?.path();
        if path.is_dir() {
            folders.push(path);
        } else if path.extension().is_some_and(|x| x == "json") {
            let text = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            files.push((name_of(path.file_stem(), &path)?, text));
        }
    }
    files.sort();
    folders.sort();
    Ok((files, folders))
}

fn name_of(name: Option<&std::ffi::OsStr>, path: &Path) -> Result<String, String> {
    name.and_then(|s| s.to_str())
        .map(str::to_string)
        .ok_or_else(|| format!("{}: its name is not UTF-8", path.display()))
}
