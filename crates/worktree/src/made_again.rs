//! What the ignore rules leave out of a folder, and which of it a build makes again with no network.
//!
//! A task's copy that has grown past what a sandbox is handed is made smaller by itself in two steps, and only by
//! what git ignores whole and a *known* tool made, as the files in it show:
//!
//! - [`Tree::caches`]: folders that hold nothing but a cache, which only makes the next small build quicker: cargo's
//!   `incremental`, and the Python tools' caches;
//! - [`Tree::build_folders`]: whole build folders of a few tools whose layout is known ([`tool_made`], [`profile`]),
//!   where each entry is one the tool writes and nothing in it was downloaded ([`holds_downloads`]).
//!
//! A `CACHEDIR.TAG` says only that a folder can be left out of a backup: a model cache and cargo's downloads carry one
//! as well, so it never makes a folder one of these. All else, however much it looks like build output, is told
//! apart ([`Kind`]) for a person to decide on.

use super::*;

/// What an entry that git leaves out is, as far as its files show.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Written by a build tool, all of it, which makes it again.
    Built,
    /// Installed or downloaded, or a build folder with downloads in it: comes back only with a network.
    Downloads,
    /// A build tool's folder with other things in it, or one a program keeps its own files in (.NET's `bin`).
    Mixed,
    /// Anything else: nothing says what made it.
    Other,
}

/// Something git leaves out of a commit: its path from the top, without a `/` at the end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOut {
    pub path: String,
    pub kind: Kind,
}

/// The tree that is asked about: a worktree, or a copy of one (`copy`) judged by the worktree's repository and index,
/// as a sandbox's work copy is, whose own `.git` is not to be believed.
#[derive(Clone, Copy)]
pub struct Tree<'a> {
    pub worktree: &'a Path,
    pub copy: Option<&'a Path>,
}

/// How deep below an ignored folder a build's folder is looked for, and in how many folders.
const DEEPEST: usize = 8;
const MOST_FOLDERS: usize = 20_000;

/// The folders cargo makes in a profile's folder (`target/debug`), and the files beside the programs it built.
const PROFILE_FOLDERS: [&str; 5] = [".fingerprint", "build", "deps", "examples", "incremental"];
const PROFILE_FILES: [&str; 3] = [".cargo-lock", ".cargo-artifact-lock", ".cargo-build-lock"];
/// The files it writes beside those folders.
const CARGO_NOTES: [&str; 4] = [
    "CACHEDIR.TAG",
    ".rustc_info.json",
    ".rustdoc_fingerprint.json",
    ".future-incompat-report.json",
];
/// What cargo puts at the end of the name of something it built.
const CARGO_ENDINGS: [&str; 11] = [
    "", ".exe", ".rlib", ".rmeta", ".so", ".a", ".dylib", ".dll", ".lib", ".wasm", ".pdb",
];

fn is_dir(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_dir())
}

fn is_file(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|m| m.is_file())
}

fn names(folder: &Path) -> Vec<String> {
    std::fs::read_dir(folder)
        .map(|r| {
            r.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

fn name_of(at: &Path) -> String {
    at.file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Is `file` beside the folder?
fn beside(folder: &Path, file: &str) -> bool {
    folder.parent().is_some_and(|p| is_file(&p.join(file)))
}

fn beside_gradle(folder: &Path) -> bool {
    [
        "build.gradle",
        "build.gradle.kts",
        "settings.gradle",
        "settings.gradle.kts",
    ]
    .iter()
    .any(|f| beside(folder, f))
}

/// Installed packages, or what a tool downloaded: packages, models, other repositories, sources.
fn downloads(folder: &Path, name: &str) -> bool {
    const NAMES: [&str; 12] = [
        "node_modules",
        "bower_components",
        ".tox",
        ".nox",
        ".m2",
        ".pnpm-store",
        "_cacache",
        // CMake's FetchContent, vcpkg, and what Next.js fetched from a network while it built.
        "_deps",
        "vcpkg_installed",
        "fetch-cache",
        // Gradle's downloaded packages.
        "modules-2",
        "archive-v0",
    ];
    if NAMES.contains(&name) || is_file(&folder.join("pyvenv.cfg")) {
        return true;
    }
    let has = |below: &str| is_dir(&folder.join(below));
    let holds = |starts: &[&str]| {
        names(folder)
            .iter()
            .any(|n| starts.iter().any(|s| n.starts_with(s)))
    };
    // Cargo's packages and git downloads, wherever its own folder (CARGO_HOME) is.
    (name == "registry" && (has("cache") || has("index") || has("src")))
        || (name == "git" && (has("db") || has("checkouts")))
        // Gradle's own program, and Swift's packages.
        || (name == "wrapper" && has("dists"))
        || (name == ".build" && (has("checkouts") || has("repositories") || has("artifacts")))
        // uv's cache, and Hugging Face's.
        || holds(&["archive-v", "wheels-v", "simple-v", "sdists-v"])
        || holds(&["models--", "datasets--", "spaces--"])
}

/// The folder a tool keeps its downloads in, one level up: CARGO_HOME, GRADLE_USER_HOME, HF_HOME.
fn downloads_home(folder: &Path) -> bool {
    ["registry", "git", "wrapper", "hub", "caches/modules-2"]
        .iter()
        .any(|below| {
            let at = folder.join(below);
            is_dir(&at) && downloads(&at, &name_of(&at))
        })
}

/// Is anything in the folder a download: a folder of one, another repository, or a packed archive?
fn holds_downloads(folder: &Path) -> bool {
    const PACKED: [&str; 8] = [
        ".zip", ".tgz", ".tar.gz", ".tar.xz", ".tar.bz2", ".tar.zst", ".whl", ".crate",
    ];
    let mut open = vec![folder.to_path_buf()];
    while let Some(at) = open.pop() {
        for name in names(&at) {
            let child = at.join(&name);
            if name == ".git" || PACKED.iter().any(|e| name.ends_with(e)) {
                return true;
            }
            if is_dir(&child) {
                if downloads(&child, &name) {
                    return true;
                }
                open.push(child);
            }
        }
    }
    false
}

/// A folder cargo builds one profile in (`target/debug`, `target/mt/release`), wherever it is and whatever its name.
fn profile(folder: &Path) -> bool {
    is_dir(&folder.join(".fingerprint")) && is_dir(&folder.join("deps"))
}

/// Is every entry of a profile's folder cargo's own? Beside its folders lie the programs and libraries it built, each
/// with a `.d` file that lists what it was built from.
fn only_cargos(folder: &Path) -> bool {
    names(folder).iter().all(|n| {
        let at = folder.join(n);
        (is_dir(&at) && PROFILE_FOLDERS.contains(&n.as_str()))
            || (is_file(&at)
                && (PROFILE_FILES.contains(&n.as_str())
                    || CARGO_ENDINGS.iter().any(|e| {
                        n.strip_suffix(e)
                            .is_some_and(|stem| is_file(&folder.join(format!("{stem}.d"))))
                    })
                    || n.ends_with(".d")))
    })
}

/// A folder that holds nothing but profiles of cargo's, themselves or in a folder for each target, and its notes.
fn only_profiles(folder: &Path) -> bool {
    let inside = names(folder);
    inside.iter().any(|n| is_dir(&folder.join(n)))
        && inside.iter().all(|n| {
            let at = folder.join(n);
            if !is_dir(&at) {
                CARGO_NOTES.contains(&n.as_str())
            } else if profile(&at) {
                only_cargos(&at)
            } else {
                (n == "tmp" && names(&at).is_empty()) || only_profiles(&at)
            }
        })
}

/// Holds nothing but a cache of cargo's or of a Python tool's.
fn cache(folder: &Path, name: &str) -> bool {
    cache_of(folder, name, &names(folder))
}

/// [`cache`], going by these names of what is in the folder.
fn cache_of(folder: &Path, name: &str, inside: &[String]) -> bool {
    let only = |known: &[&str], version: bool| {
        inside.iter().all(|n| {
            known.contains(&n.as_str()) || (version && n.starts_with(|c: char| c.is_ascii_digit()))
        })
    };
    const NOTES: [&str; 2] = ["CACHEDIR.TAG", ".gitignore"];
    match name {
        // One folder for each crate, with the compiler's sessions (`s-...`) in it.
        "incremental" => {
            folder.parent().is_some_and(profile)
                && inside.iter().all(|n| {
                    let krate = folder.join(n);
                    is_dir(&krate) && names(&krate).iter().all(|s| s.starts_with("s-"))
                })
        }
        "__pycache__" => inside
            .iter()
            .all(|n| (n.ends_with(".pyc") || n.contains(".pyc.")) && is_file(&folder.join(n))),
        ".pytest_cache" => only(&["CACHEDIR.TAG", ".gitignore", "README.md", "v"], false),
        ".mypy_cache" => only(&[NOTES[0], NOTES[1], "missing_stubs"], true),
        ".ruff_cache" => only(&NOTES, true),
        _ => false,
    }
}

/// A whole build folder of Maven, Gradle or Next.js, beside the project file it is built from, with nothing in it but
/// what the tool writes there. Of other tools the folder is not known well enough to tell a person's file from
/// theirs: those are left to the person.
fn tool_made(folder: &Path, name: &str) -> bool {
    tool_made_of(folder, name, &names(folder))
}

/// [`tool_made`], going by these names of what is in the folder.
fn tool_made_of(folder: &Path, name: &str, inside: &[String]) -> bool {
    const MAVEN: &[&str] = &[
        "classes",
        "test-classes",
        "generated-sources",
        "generated-test-sources",
        "maven-archiver",
        "maven-status",
        "surefire-reports",
        "failsafe-reports",
    ];
    const GRADLE: &[&str] = &[
        "classes",
        "generated",
        "intermediates",
        "kotlin",
        "libs",
        "outputs",
        "reports",
        "resources",
        "test-results",
        "tmp",
    ];
    const NEXT: &[&str] = &[
        "BUILD_ID",
        "build",
        "cache",
        "diagnostics",
        "server",
        "static",
        "trace",
        "types",
        "app-build-manifest.json",
        "app-path-routes-manifest.json",
        "build-manifest.json",
        "export-marker.json",
        "images-manifest.json",
        "next-minimal-server.js.nft.json",
        "next-server.js.nft.json",
        "package.json",
        "prerender-manifest.json",
        "react-loadable-manifest.json",
        "required-server-files.json",
        "routes-manifest.json",
    ];
    let (known, files): (&[&str], &[&str]) = match name {
        "target" if beside(folder, "pom.xml") => (MAVEN, &[".jar", ".jar.original", ".war"]),
        "build" if beside_gradle(folder) => (GRADLE, &[]),
        ".next" if beside(folder, "package.json") => (NEXT, &[]),
        _ => return false,
    };
    inside.iter().all(|n| {
        known.contains(&n.as_str())
            || (files.iter().any(|e| n.ends_with(e)) && is_file(&folder.join(n)))
    })
}

/// Did a tool make this folder, as what is in it shows? A folder's name says only which tool to look for: a person may
/// keep their target groups in a folder called `target`. A name no tool is known by is never one, and neither is a
/// folder without the marks a tool leaves, which is then taken for a person's own. This is the one rule for what a
/// commit and a plain folder's history leave out ([`BUILD_OUTPUT`]), and for where an agent's search does not look
/// (`dist`, `build` and Python's `.venv` as well). What the system leaves in a folder (`.DS_Store`) says nothing either
/// way. A folder of another name is a tool's only where cargo built in it: such a one is asked about in a person's own
/// `target` ([`may_be_built`]). It says nothing of whether the folder may be deleted: that is [`Tree::caches`] and
/// [`Tree::build_folders`], which ask for more.
pub fn made_by_a_tool(folder: &Path) -> bool {
    if !is_dir(folder) {
        return false;
    }
    let name = name_of(folder);
    let any_beside = |files: &[&str]| files.iter().any(|f| beside(folder, f));
    match name.as_str() {
        "node_modules" => installed_packages(folder),
        "target" => {
            cargos_whole(folder, 2)
                || (any_beside(&["pom.xml"])
                    && [
                        "classes",
                        "test-classes",
                        "maven-archiver",
                        "maven-status",
                        "surefire-reports",
                    ]
                    .iter()
                    .any(|n| is_dir(&folder.join(n))))
                || (any_beside(&["build.sbt"])
                    && names(folder)
                        .iter()
                        .any(|n| n == "streams" || n.starts_with("scala-")))
        }
        "__pycache__" => {
            let inside = entries(folder);
            !inside.is_empty()
                && inside.iter().all(|(n, kind)| {
                    kind.is_file()
                        && (n.contains(".pyc.")
                            || [".pyc", ".pyo", ".nbi", ".nbc"]
                                .iter()
                                .any(|e| n.ends_with(e)))
                })
        }
        ".pytest_cache" | ".mypy_cache" | ".ruff_cache" => {
            let inside = entry_names(folder);
            !inside.is_empty() && cache_of(folder, &name, &inside)
        }
        ".venv" | "venv" => is_file(&folder.join("pyvenv.cfg")),
        "dist" | "build" => {
            cargo_builds_here(folder)
                || is_file(&folder.join("CMakeCache.txt"))
                || tool_made_of(folder, &name, &entry_names(folder))
                || (any_beside(&["package.json", "pyproject.toml", "setup.py"])
                    && only_built_files(folder))
        }
        _ => cargo_builds_here(folder),
    }
}

/// Is the folder at `rel` (from the top) one to ask [`made_by_a_tool`] about when files are taken in? One with a name of
/// [`BUILD_OUTPUT`], or any folder in a `target`: where that is a person's own, a program may be built inside it.
pub fn may_be_built(rel: &str) -> bool {
    let mut up = rel.rsplit('/');
    up.next().is_some_and(|name| BUILD_OUTPUT.contains(&name)) || up.any(|name| name == "target")
}

/// What is in the folder, each with what it is, but for what the system and office programs leave ([`CLUTTER`]).
fn entries(folder: &Path) -> Vec<(String, std::fs::FileType)> {
    std::fs::read_dir(folder)
        .map(|r| {
            r.flatten()
                .filter_map(|e| {
                    Some((
                        e.file_name().to_string_lossy().into_owned(),
                        e.file_type().ok()?,
                    ))
                })
                .filter(|(n, kind)| !is_clutter(n, kind.is_dir()))
                .collect()
        })
        .unwrap_or_default()
}

fn entry_names(folder: &Path) -> Vec<String> {
    entries(folder).into_iter().map(|(n, _)| n).collect()
}

/// How many entries of one folder are looked into for a tool's marks, so that a huge folder holds nothing up.
const MOST_LOOKED_INTO: usize = 2000;

/// Holds packages npm, pnpm or Yarn installed: one of their notes, or a package with its `package.json`. What a tool
/// keeps there without any package has a name that starts with a dot (`.cache`, `.vite`).
fn installed_packages(folder: &Path) -> bool {
    let inside = entries(folder);
    let package = |at: &Path| is_file(&at.join("package.json"));
    !inside.is_empty()
        && (inside.iter().all(|(n, _)| n.starts_with('.'))
            || [
                ".bin",
                ".package-lock.json",
                ".modules.yaml",
                ".pnpm",
                ".yarn-integrity",
                ".yarn-state.yml",
            ]
            .iter()
            .any(|n| inside.iter().any(|(i, _)| i == n))
            || inside
                .iter()
                .filter(|(_, kind)| !kind.is_file())
                .take(MOST_LOOKED_INTO)
                .any(|(n, _)| {
                    let at = folder.join(n);
                    package(&at)
                        || (n.starts_with('@')
                            && names(&at)
                                .iter()
                                .take(MOST_LOOKED_INTO)
                                .any(|below| package(&at.join(below))))
                }))
}

/// Did cargo build right here: is its own note in the folder, or is it a profile's folder?
fn cargo_builds_here(folder: &Path) -> bool {
    is_file(&folder.join(".rustc_info.json")) || profile(folder)
}

/// Is a `target` cargo's as a whole? It is when cargo built right in it, or a profile's folder lies in it (a note of the
/// person's beside those changes nothing). Where cargo was sent to folders below it (`target/mt/ARCH/release`), it is
/// only while there is nothing else: a person's own `target` with a program built inside it is theirs, and the folder
/// inside is asked about by itself. `deeper` is how many more folders down to look.
fn cargos_whole(folder: &Path, deeper: usize) -> bool {
    let inside = entries(folder);
    let folders = || inside.iter().filter(|(_, kind)| kind.is_dir());
    cargo_builds_here(folder)
        || folders()
            .take(MOST_LOOKED_INTO)
            .any(|(n, _)| profile(&folder.join(n)))
        || (deeper > 0
            && folders().next().is_some()
            && inside.iter().all(|(n, kind)| {
                let at = folder.join(n);
                if kind.is_dir() {
                    n != "target"
                        && !is_file(&at.join("Cargo.toml"))
                        && cargos_whole(&at, deeper - 1)
                } else {
                    CARGO_NOTES.contains(&n.as_str())
                }
            }))
}

/// Holds files, and among the first few hundred none but what a tool that packs a web page or a Python package writes.
fn only_built_files(folder: &Path) -> bool {
    const ENDINGS: [&str; 14] = [
        ".js", ".mjs", ".cjs", ".css", ".map", ".html", ".json", ".ts", ".wasm", ".woff", ".woff2",
        ".whl", ".tar.gz", ".py",
    ];
    let mut open = vec![folder.to_path_buf()];
    let mut files = 0;
    while let Some(at) = open.pop() {
        for (name, kind) in entries(&at) {
            if kind.is_dir() {
                open.push(at.join(&name));
            } else if ENDINGS.iter().any(|e| name.ends_with(e)) {
                files += 1;
            } else {
                return false;
            }
            if files + open.len() > 300 {
                return files > 0;
            }
        }
    }
    files > 0
}

/// Does the folder look like one a build tool writes to? Only for what a person is told of it.
fn looks_built(folder: &Path, name: &str) -> bool {
    let beside_a = |endings: &[&str]| {
        folder.parent().is_some_and(|p| {
            names(p)
                .iter()
                .any(|n| endings.iter().any(|e| n.ends_with(e)))
        })
    };
    let beside = |file: &str| beside(folder, file);
    profile(folder)
        || names(folder).iter().any(|n| profile(&folder.join(n)))
        || is_file(&folder.join("CMakeCache.txt"))
        || match name {
            "target" => beside("Cargo.toml") || beside("pom.xml") || beside("build.sbt"),
            "build" | ".gradle" => beside_gradle(folder) || beside("pubspec.yaml"),
            "bin" | "obj" => beside_a(&[".csproj", ".fsproj", ".vbproj"]),
            ".build" => beside("Package.swift"),
            "_build" => beside("mix.exs") || beside("dune-project"),
            "dist-newstyle" => beside_a(&[".cabal", "cabal.project"]),
            ".zig-cache" | "zig-cache" => beside("build.zig"),
            ".next" | ".nuxt" | ".svelte-kit" | ".turbo" | ".angular" => beside("package.json"),
            "__pycache__" | ".pytest_cache" | ".mypy_cache" | ".ruff_cache" => true,
            _ => false,
        }
}

fn kind_of(at: &Path) -> Kind {
    let name = name_of(at);
    if !is_dir(at) || std::fs::symlink_metadata(at.join(".git")).is_ok() {
        Kind::Other
    } else if downloads(at, &name) || downloads_home(at) {
        Kind::Downloads
    } else if !looks_built(at, &name) {
        Kind::Other
    } else if holds_downloads(at) {
        Kind::Downloads
    } else if cache(at, &name)
        || tool_made(at, &name)
        || (profile(at) && only_cargos(at))
        || only_profiles(at)
    {
        Kind::Built
    } else {
        Kind::Mixed
    }
}

impl Tree<'_> {
    fn top(&self) -> &Path {
        self.copy.unwrap_or(self.worktree)
    }

    /// Paths `git ls-files` names in this tree, with these options.
    fn listed(&self, options: &[&str]) -> Result<Vec<String>, String> {
        let mut args: Vec<&str> = Vec::new();
        let (git_dir, index, top);
        let out = match self.copy {
            None => {
                args.extend(["ls-files", "-z"]);
                args.extend(options);
                command(self.worktree, &args).output()
            }
            Some(copy) => {
                git_dir = one_line(self.worktree, &["rev-parse", "--absolute-git-dir"])?;
                index = Path::new(&git_dir).join("index");
                top = copy.to_string_lossy().into_owned();
                args.extend(["--git-dir", &git_dir, "--work-tree", &top, "ls-files", "-z"]);
                args.extend(options);
                // Run in the copy, so the paths are said from its top.
                command(copy, &args).env("GIT_INDEX_FILE", index).output()
            }
        }
        .map_err(|e| format!("git could not be started: {e}"))?;
        if !out.status.success() {
            return Err(format!(
                "git ls-files failed: {}",
                String::from_utf8_lossy(&out.stderr).trim()
            ));
        }
        Ok(out
            .stdout
            .split(|b| *b == 0)
            .filter(|p| !p.is_empty())
            .map(|p| String::from_utf8_lossy(p).into_owned())
            .collect())
    }

    /// Everything the ignore rules leave out: a folder that is left out whole is one entry, and is not looked into.
    pub fn left_out(&self) -> Result<Vec<LeftOut>, String> {
        Ok(self.with_kinds(self.left_out_paths()?))
    }

    fn with_kinds(&self, paths: Vec<String>) -> Vec<LeftOut> {
        paths
            .into_iter()
            .map(|path| LeftOut {
                kind: kind_of(&self.top().join(&path)),
                path,
            })
            .collect()
    }

    pub(crate) fn left_out_paths(&self) -> Result<Vec<String>, String> {
        Ok(only_ruled_out(
            self.listed(&["--others", "--ignored", "--exclude-standard", "--directory"])?
                .iter()
                .map(|p| p.trim_end_matches('/').to_string())
                .collect(),
        ))
    }

    /// The build-output folders ([`BUILD_OUTPUT`]) that no ignore rule leaves out, and that a task's commits leave out
    /// all the same ([`commit_work`]). Only for a person to decide on: the project has no rule that says so. Where a
    /// plain folder's history holds a file in such a folder, only what else is in it is named.
    pub fn build_output_without_a_rule(&self) -> Result<Vec<LeftOut>, String> {
        let mut seen = Seen::default();
        let mut found: Vec<String> = self
            .listed(&["--others", "--exclude-standard", "--directory"])?
            .iter()
            .filter_map(|p| {
                let folder = build_output_at(self.top(), self.worktree, p, &mut seen)?;
                Some(if seen.holds_some_of(&folder) {
                    p.trim_end_matches('/').to_string()
                } else {
                    folder
                })
            })
            .collect();
        found.sort();
        found.dedup();
        Ok(self.with_kinds(found))
    }

    /// What was made in the task since the commit `base` it is counted from, and goes with its work: the highest folders
    /// that hold nothing of `base` and nothing git leaves out, and new files beside older ones. While a merge is in
    /// progress nothing is named, since it cannot be told what came from the other side.
    pub fn made_since(&self, base: &str) -> Result<Vec<String>, String> {
        if in_progress(self.worktree).is_some() {
            return Ok(Vec::new());
        }
        let apart: Vec<String> = self
            .left_out_paths()?
            .into_iter()
            .chain(
                self.build_output_without_a_rule()?
                    .into_iter()
                    .map(|l| l.path),
            )
            .collect();
        let older = split_names(&git(
            self.worktree,
            &["ls-tree", "-r", "-z", "--name-only", base],
        )?);
        let mut shared = std::collections::HashSet::new();
        for path in older.iter().chain(&apart) {
            shared.extend(path.match_indices('/').map(|(i, _)| &path[..i]));
            shared.insert(path.as_str());
        }
        let mut made = std::collections::BTreeSet::new();
        for path in self.listed(&["--cached", "--others", "--exclude-standard"])? {
            if apart.iter().any(|a| Path::new(&path).starts_with(a)) {
                continue;
            }
            let highest = path
                .match_indices('/')
                .map(|(i, _)| &path[..i])
                .chain([path.as_str()])
                .find(|p| !shared.contains(p));
            if let Some(p) = highest.filter(|p| self.top().join(p).symlink_metadata().is_ok()) {
                made.insert(p.to_string());
            }
        }
        Ok(made.into_iter().collect())
    }

    /// Is nothing at `path` tracked, or a new file git would add: all of it is left out by the ignore rules? A
    /// question git does not answer counts as no.
    pub fn wholly_left_out(&self, path: &str) -> bool {
        self.listed(&["--cached", "--", path])
            .is_ok_and(|l| l.is_empty())
            && self
                .listed(&["--others", "--exclude-standard", "--", path])
                .is_ok_and(|l| l.is_empty())
    }

    /// The folders that hold nothing but a cache of cargo's or of a Python tool's. `kept` are folders not to be named,
    /// nor anything in or around them.
    pub fn caches(&self, kept: &[String]) -> Result<Vec<String>, String> {
        self.found(kept, cache)
    }

    /// The whole folders a known build tool made and makes again with no network: for cargo each profile's folder
    /// (`target/debug`), of a project whose `Cargo.toml` is here; for others see [`tool_made`]. `kept` as above.
    pub fn build_folders(&self, kept: &[String]) -> Result<Vec<String>, String> {
        let top = self.top();
        self.found(kept, |at, name| {
            let cargos = || {
                profile(at)
                    && only_cargos(at)
                    && at
                        .ancestors()
                        .skip(1)
                        .take_while(|a| a.starts_with(top))
                        .any(|a| is_file(&a.join("Cargo.toml")))
            };
            (tool_made(at, name) || cargos()) && !holds_downloads(at)
        })
    }

    /// The folders that `is` takes, in what the ignore rules leave out. Installed packages, downloads and other
    /// repositories are not looked into, nor the inside of a cargo build but for its cache.
    fn found(
        &self,
        kept: &[String],
        is: impl Fn(&Path, &str) -> bool,
    ) -> Result<Vec<String>, String> {
        let top = self.top();
        let mut found = Vec::new();
        for entry in self.left_out_paths()? {
            let mut open = vec![(entry, 0)];
            let mut looked = 0;
            while let Some((rel, depth)) = open.pop() {
                let at = top.join(&rel);
                let name = name_of(&at);
                if !is_dir(&at) {
                    continue;
                }
                looked += 1;
                if looked > MOST_FOLDERS {
                    break;
                }
                if std::fs::symlink_metadata(at.join(".git")).is_ok() || downloads(&at, &name) {
                    continue;
                }
                if is(&at, &name) {
                    found.push(rel);
                } else if depth < DEEPEST {
                    let build = profile(&at);
                    open.extend(
                        names(&at)
                            .into_iter()
                            .filter(|n| {
                                !build
                                    || n == "incremental"
                                    || !PROFILE_FOLDERS.contains(&n.as_str())
                            })
                            .map(|n| (format!("{rel}/{n}"), depth + 1)),
                    );
                }
            }
        }
        found.retain(|f| {
            !kept.iter().any(|k| {
                f == k || f.starts_with(&format!("{k}/")) || k.starts_with(&format!("{f}/"))
            }) && self.wholly_left_out(f)
        });
        Ok(found)
    }
}
