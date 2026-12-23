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

/// Is the folder one of installed packages, or of what a tool downloaded?
pub fn is_downloads(folder: &Path) -> bool {
    downloads(folder, &name_of(folder))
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
    const NOTES: [&str; 4] = [
        "CACHEDIR.TAG",
        ".rustc_info.json",
        ".rustdoc_fingerprint.json",
        ".future-incompat-report.json",
    ];
    let inside = names(folder);
    inside.iter().any(|n| is_dir(&folder.join(n)))
        && inside.iter().all(|n| {
            let at = folder.join(n);
            if !is_dir(&at) {
                NOTES.contains(&n.as_str())
            } else if profile(&at) {
                only_cargos(&at)
            } else {
                (n == "tmp" && names(&at).is_empty()) || only_profiles(&at)
            }
        })
}

/// Holds nothing but a cache of cargo's or of a Python tool's.
fn cache(folder: &Path, name: &str) -> bool {
    let only = |known: &[&str], version: bool| {
        names(folder).iter().all(|n| {
            known.contains(&n.as_str()) || (version && n.starts_with(|c: char| c.is_ascii_digit()))
        })
    };
    const NOTES: [&str; 2] = ["CACHEDIR.TAG", ".gitignore"];
    match name {
        // One folder for each crate, with the compiler's sessions (`s-...`) in it.
        "incremental" => {
            folder.parent().is_some_and(profile)
                && names(folder).iter().all(|n| {
                    let krate = folder.join(n);
                    is_dir(&krate) && names(&krate).iter().all(|s| s.starts_with("s-"))
                })
        }
        "__pycache__" => names(folder)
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
    names(folder).iter().all(|n| {
        known.contains(&n.as_str())
            || (files.iter().any(|e| n.ends_with(e)) && is_file(&folder.join(n)))
    })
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

    fn left_out_paths(&self) -> Result<Vec<String>, String> {
        let listed: std::collections::BTreeSet<String> = self
            .listed(&["--others", "--ignored", "--exclude-standard", "--directory"])?
            .iter()
            .map(|p| p.trim_end_matches('/').to_string())
            .filter(|p| !p.is_empty())
            .collect();
        // Git names a folder that no rule leaves out as well when all that is in it is left out: only what the rules
        // themselves leave out is taken.
        let around: std::collections::BTreeSet<&str> = listed
            .iter()
            .flat_map(|p| p.match_indices('/').map(|(i, _)| &p[..i]))
            .collect();
        Ok(listed
            .iter()
            .filter(|p| !around.contains(p.as_str()))
            .cloned()
            .collect())
    }

    /// The build-output folders ([`BUILD_OUTPUT`]) that no ignore rule leaves out, and that a task's commits leave out
    /// all the same ([`commit_work`]). Only for a person to decide on: the project has no rule that says so.
    pub fn build_output_without_a_rule(&self) -> Result<Vec<LeftOut>, String> {
        let mut seen = std::collections::BTreeMap::new();
        let mut found: Vec<String> = self
            .listed(&["--others", "--exclude-standard", "--directory"])?
            .iter()
            .filter_map(|p| build_output_of(self.worktree, p, &mut seen))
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
