//! The parts of a project kept unchanged on purpose: copies of other work that the project pins, so that an agent
//! told to tidy or refactor the project leaves them as they are instead of proposing changes that break the pin.
//!
//! A real survey of a project proposed three changes to a folder copied from another project, whose files' checksums
//! the project pins and tests: the note every agent has ([`LOOK_NOTE`](crate::engine)) names "a pinned checksum" as a
//! sign of a part kept on purpose, and the agent still never opened the file that pins them. So Workroom looks for
//! the signs itself, the same way for any project, and names the paths:
//!
//! - **a checksum list** (`*.sha256`, `SHA256SUMS`, `checksums.txt`, in the project's top folder or one below)
//!   whose lines name files of the project: the folders of those files;
//! - **git submodules** (`.gitmodules`): another repository's code at a pinned commit;
//! - **a folder named for other projects' code** (`vendor`, `vendored`, `third_party`, `third-party`), in the top
//!   folder or one below.
//!
//! It reads names and small files, runs nothing, and changes nothing.

use std::path::Path;

/// The most paths named: past these, the agent is told the list is cut.
const MOST: usize = 12;
/// The biggest checksum list read.
const BIGGEST_LIST: u64 = 256 * 1024;
/// Names of folders that are not looked in when what is in them shows that a tool made it
/// (`worktree::made_by_a_tool`): its output and installed packages, never the project's own choice.
const MADE: [&str; 7] = [
    "node_modules",
    "target",
    ".venv",
    "venv",
    "dist",
    "build",
    "__pycache__",
];
/// Folder names that say they hold other projects' code.
const COPY_FOLDERS: [&str; 4] = ["vendor", "vendored", "third_party", "third-party"];

/// One part of a project kept unchanged on purpose.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pinned {
    /// Its path in the project: a folder ends with `/`.
    pub path: String,
    /// What shows it, in words: "its files' checksums are listed in scripts/vendored.sha256".
    pub why: String,
}

/// Whether a file's name is that of a checksum list.
fn is_checksum_list(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    n.ends_with(".sha256")
        || n.ends_with(".sha256sum")
        || n.ends_with(".sha256sums")
        || matches!(
            n.as_str(),
            "sha256sums" | "sha256sums.txt" | "checksums.txt"
        )
}

/// The files of the project at `root` that a checksum list's `text` names: a line with a SHA-256 (64 hex digits) and
/// a path, as `sha256sum` writes them (`HASH  path`, `HASH *path`) or the other way round. A path is read from the
/// project's top folder, else from the list's own folder (`at`, relative to the top).
fn listed_files(root: &Path, at: &str, text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let words: Vec<&str> = line.split_whitespace().collect();
        let Some(h) = words.iter().position(|w| {
            let w = w.strip_prefix("sha256:").unwrap_or(w);
            w.len() == 64 && w.chars().all(|c| c.is_ascii_hexdigit())
        }) else {
            continue;
        };
        for (i, w) in words.iter().enumerate() {
            if i == h {
                continue;
            }
            let p = w.trim_start_matches('*').trim_start_matches("./");
            if p.is_empty() || p.starts_with('/') || p.split('/').any(|s| s == "..") {
                continue;
            }
            let from_list = if at.is_empty() {
                p.to_string()
            } else {
                format!("{at}/{p}")
            };
            if root.join(p).is_file() {
                out.push(p.to_string());
            } else if root.join(&from_list).is_file() {
                out.push(from_list);
            }
        }
    }
    out
}

/// A file's folder in the project, ending with `/`; the file itself when it sits in the top folder.
fn folder_of(file: &str) -> String {
    match file.rsplit_once('/') {
        Some((dir, _)) => format!("{dir}/"),
        None => file.to_string(),
    }
}

/// The folders to look in: the project's top folder ("") and each folder in it, but those of other tools.
fn places(root: &Path) -> Vec<String> {
    let mut out = vec![String::new()];
    let Ok(entries) = std::fs::read_dir(root) else {
        return out;
    };
    let mut dirs: Vec<String> = entries
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .filter(|n| {
            n != ".git" && !(MADE.contains(&n.as_str()) && worktree::made_by_a_tool(&root.join(n)))
        })
        .collect();
    dirs.sort();
    out.extend(dirs);
    out
}

/// The parts of the project at `root` kept unchanged on purpose, by path, each with what shows it; a folder inside
/// one already named is left out.
pub fn pinned(root: &Path) -> Vec<Pinned> {
    let mut found: Vec<Pinned> = Vec::new();
    let mut add = |path: String, why: String| {
        if !found.iter().any(|p| p.path == path) {
            found.push(Pinned { path, why });
        }
    };
    for at in places(root) {
        let dir = root.join(&at);
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        let mut names: Vec<(String, bool)> = entries
            .flatten()
            .filter_map(|e| {
                let is_dir = e.file_type().ok()?.is_dir();
                Some((e.file_name().to_str()?.to_string(), is_dir))
            })
            .collect();
        names.sort();
        for (name, is_dir) in names {
            let rel = if at.is_empty() {
                name.clone()
            } else {
                format!("{at}/{name}")
            };
            if is_dir {
                if COPY_FOLDERS.contains(&name.to_ascii_lowercase().as_str()) {
                    add(
                        format!("{rel}/"),
                        "its folder's name says it holds other projects' code".into(),
                    );
                }
                continue;
            }
            if !is_checksum_list(&name)
                || std::fs::metadata(dir.join(&name)).map_or(true, |m| m.len() > BIGGEST_LIST)
            {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(dir.join(&name)) else {
                continue;
            };
            for file in listed_files(root, &at, &text) {
                add(
                    folder_of(&file),
                    format!("its files' checksums are listed in {rel}"),
                );
            }
        }
    }
    if let Ok(text) = std::fs::read_to_string(root.join(".gitmodules")) {
        for line in text.lines() {
            if let Some(("path", p)) = line.split_once('=').map(|(k, v)| (k.trim(), v.trim())) {
                if !p.is_empty() && !p.split('/').any(|s| s == "..") {
                    add(
                        format!("{}/", p.trim_end_matches('/')),
                        "a git submodule: another repository's code at a pinned commit".into(),
                    );
                }
            }
        }
    }
    let all = found.clone();
    found.retain(|p| {
        !all.iter()
            .any(|o| o.path != p.path && o.path.ends_with('/') && p.path.starts_with(&o.path))
    });
    found.sort_by(|a, b| a.path.cmp(&b.path));
    found
}

/// What an agent is told of the parts kept unchanged; none without any.
pub fn agent_note(found: &[Pinned]) -> Option<String> {
    if found.is_empty() {
        return None;
    }
    let mut lines: Vec<String> = found
        .iter()
        .take(MOST)
        .map(|p| format!("- {} ({})", p.path, p.why))
        .collect();
    if found.len() > MOST {
        lines.push(format!("- and {} more like these", found.len() - MOST));
    }
    Some(format!(
        "\n\nThese parts of the project look kept unchanged on purpose, as copies of other work or pinned:\n{}\n\
         Read what pins one before you judge it. A change there breaks its pin, or is lost when the copy is next \
         brought up to date: leave them as they are, and where one needs a change, name it as a change to make where \
         it comes from.",
        lines.join("\n")
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn project(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("wr-pinned-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let r = d.as_path();
        for f in [
            "gate/app_gate.py",
            "gate/__init__.py",
            "src/app.py",
            "dist/out.bin",
        ] {
            std::fs::create_dir_all(r.join(f).parent().unwrap()).unwrap();
            std::fs::write(r.join(f), "x").unwrap();
        }
        d
    }

    #[test]
    fn a_checksum_list_names_the_folders_of_the_files_it_pins() {
        let d = project("t1");
        let r = d.as_path();
        std::fs::create_dir_all(r.join("scripts")).unwrap();
        let hash = "a".repeat(64);
        std::fs::write(
            r.join("scripts/vendored.sha256"),
            format!(
                "{hash}  gate/app_gate.py\n{hash} *gate/__init__.py\n# a comment\n{hash}  gone/away.py\nnot a line\n"
            ),
        )
        .unwrap();
        // A release's list of files the project does not hold names nothing.
        std::fs::write(
            r.join("SHA256SUMS"),
            format!("{hash}  workroom-x86_64.tar.gz\n"),
        )
        .unwrap();
        let found = pinned(r);
        assert_eq!(
            found,
            vec![Pinned {
                path: "gate/".into(),
                why: "its files' checksums are listed in scripts/vendored.sha256".into()
            }]
        );
        let told = agent_note(&found).unwrap();
        assert!(
            told.contains("- gate/ (its files' checksums are listed in scripts/vendored.sha256)")
        );
        assert!(told.contains("leave them as they are"));
    }

    #[test]
    fn a_path_in_a_list_is_read_from_the_lists_folder_too_and_a_top_file_is_named_itself() {
        let d = project("t2");
        let r = d.as_path();
        let hash = "B".repeat(64);
        std::fs::write(r.join("gate/files.sha256"), format!("app_gate.py {hash}\n")).unwrap();
        std::fs::write(r.join("top.py"), "x").unwrap();
        std::fs::write(
            r.join("checksums.txt"),
            format!("sha256:{hash} top.py ../src/app.py\n"),
        )
        .unwrap();
        let paths: Vec<String> = pinned(r).into_iter().map(|p| p.path).collect();
        assert_eq!(paths, vec!["gate/".to_string(), "top.py".to_string()]);
    }

    #[test]
    fn submodules_and_folders_named_for_copies_are_named_once_and_outer_folders_win() {
        let d = project("t3");
        let r = d.as_path();
        std::fs::write(
            r.join(".gitmodules"),
            "[submodule \"pi\"]\n\tpath = vendor/pi-mono\n\turl = https://example.invalid/pi.git\n",
        )
        .unwrap();
        std::fs::create_dir_all(r.join("vendor/pi-mono")).unwrap();
        std::fs::create_dir_all(r.join("src/third_party")).unwrap();
        std::fs::create_dir_all(r.join("node_modules/vendor")).unwrap();
        std::fs::write(r.join("node_modules/vendor/package.json"), "{}").unwrap();
        let found = pinned(r);
        let paths: Vec<&str> = found.iter().map(|p| p.path.as_str()).collect();
        assert_eq!(paths, vec!["src/third_party/", "vendor/"]);
        assert!(found[1].why.contains("other projects' code"));
    }

    #[test]
    fn a_folder_of_the_persons_own_is_looked_in_whatever_it_is_called() {
        let d = project("own");
        let r = d.as_path();
        std::fs::create_dir_all(r.join("build/plans")).unwrap();
        std::fs::write(r.join("build/plans/house.pdf"), "x").unwrap();
        std::fs::write(
            r.join("build/SHA256SUMS"),
            format!("{}  plans/house.pdf\n", "c".repeat(64)),
        )
        .unwrap();
        // One a tool filled is not: CMake's note is in it.
        std::fs::create_dir_all(r.join("dist/vendor")).unwrap();
        std::fs::write(r.join("dist/CMakeCache.txt"), "x").unwrap();
        let paths: Vec<String> = pinned(r).into_iter().map(|p| p.path).collect();
        assert_eq!(paths, ["build/plans/"]);
    }

    #[test]
    fn a_project_with_none_is_told_nothing_and_a_long_list_is_cut() {
        let d = project("none");
        assert!(pinned(&d).is_empty());
        assert_eq!(agent_note(&[]), None);
        let many: Vec<Pinned> = (0..MOST + 3)
            .map(|i| Pinned {
                path: format!("p{i}/"),
                why: "w".into(),
            })
            .collect();
        let told = agent_note(&many).unwrap();
        assert_eq!(told.matches("\n- p").count(), MOST);
        assert!(told.contains("- and 3 more like these"));
    }
}
