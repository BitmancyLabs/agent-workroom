//! Finds the page's built files in `web/` and says whether they are what `web-app/` holds now. git ignores them, so they
//! are missing in a new clone and older than their source after a pull. `build.rs` puts what this finds into the
//! program; the tests of `api/mod.rs` run it on made-up folders.

use std::fs;
use std::path::Path;

use sha2::{Digest, Sha256};

/// The files the page's build writes and the server serves.
pub const BUILT: [&str; 5] = [
    "ui.js",
    "ui-pages.js",
    "ui-graph.js",
    "ui.css",
    "ui-licences.txt",
];
/// What they were built from and what they were then: the SHA-256 and the path of every source file and of each built
/// one, written last by the build itself (`web-app/vite.config.ts`, `source`), in the way of `sha256sum`.
pub const SOURCE: &str = "ui-source.txt";

#[derive(Debug, PartialEq)]
pub enum Page {
    /// The first of the files that is not there.
    Missing(&'static str),
    /// The first source file that is not as it was when the page was built, or built file that is not as it was written.
    Older(String),
    Fresh,
}

/// How the built page stands to its source; `top` is the folder that holds `web` and `web-app`.
pub fn look(top: &Path) -> Result<Page, String> {
    let web = top.join("web");
    if let Some(gone) = BUILT
        .iter()
        .chain([&SOURCE])
        .find(|f| !web.join(f).is_file())
    {
        return Ok(Page::Missing(gone));
    }
    let was = read(&web.join(SOURCE))?;
    let mut files: Vec<String> = BUILT.iter().map(|f| format!("web/{f}")).collect();
    for dir in ["web-app", "web/design"] {
        list(top, dir, &mut files)?;
    }
    files.sort();
    let mut now = Vec::new();
    for file in &files {
        let bytes = fs::read(top.join(file)).map_err(|e| format!("{file}: {e}"))?;
        let sum: String = Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        now.push(format!("{sum}  {file}"));
    }
    let was: Vec<&str> = was.lines().collect();
    let differs = now
        .iter()
        .map(String::as_str)
        .find(|l| !was.contains(l))
        .or_else(|| was.iter().copied().find(|l| !now.iter().any(|n| n == l)));
    Ok(match differs {
        Some(line) => Page::Older(line.split_once("  ").map_or(line, |(_, f)| f).to_string()),
        None => Page::Fresh,
    })
}

fn read(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))
}

/// Every file below `dir`, as a path from `top`, but the packages.
fn list(top: &Path, dir: &str, files: &mut Vec<String>) -> Result<(), String> {
    let said = |e: std::io::Error| format!("{dir}: {e}");
    for entry in fs::read_dir(top.join(dir)).map_err(said)? {
        let entry = entry.map_err(said)?;
        let name = entry.file_name();
        let name = name
            .to_str()
            .ok_or_else(|| format!("{dir}: a name in it is not UTF-8"))?;
        let kind = entry.file_type().map_err(said)?;
        let path = format!("{dir}/{name}");
        if kind.is_dir() && name != "node_modules" {
            list(top, &path, files)?;
        } else if kind.is_file() {
            files.push(path);
        }
    }
    Ok(())
}
