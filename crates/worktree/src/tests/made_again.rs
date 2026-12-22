//! Tests of `made_again.rs`: what may go from a task's copy without asking, and what never does. Each kind of thing a
//! build cannot make again with no network has a made-up project of its own.

use super::*;
use crate::made_again::{Kind, Tree};

const TAG: &str = "Signature: 8a477f597d28d172789f06886806bc55\n# made by a tool\n";

fn put(top: &Path, files: &[(&str, &str)]) {
    for (file, text) in files {
        let path = top.join(file);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }
}

/// What cargo writes into a profile's folder `at`, for one program.
fn cargo_built(top: &Path, at: &str) {
    for file in [
        ".cargo-lock",
        ".fingerprint/app-1/dep-bin-app",
        "build/app-1/output",
        "deps/app-1",
        "incremental/app-1/s-a-b-c/query-cache.bin",
        "incremental/app-1/s-a-b.lock",
        "app",
        "app.d",
        "libapp.rlib",
        "libapp.d",
    ] {
        put(top, &[(&format!("{at}/{file}"), "x")]);
    }
}

/// A worktree of a project whose ignore rules are `rules`, with `files` put in it after the commit.
fn with(name: &str, rules: &str, files: &[(&str, &str)]) -> (Temp, PathBuf) {
    let (temp, dir, wt) = repo(name);
    std::fs::write(dir.join(".gitignore"), rules).unwrap();
    commit_all(&dir, "ignore", "test").unwrap().unwrap();
    worktree_add(&dir, &wt, "task/t1", "main").unwrap();
    put(&wt, files);
    (temp, wt)
}

fn tree(wt: &Path) -> Tree<'_> {
    Tree {
        worktree: wt,
        copy: None,
    }
}

fn sorted(mut paths: Vec<String>) -> Vec<String> {
    paths.sort();
    paths
}

fn caches(wt: &Path) -> Vec<String> {
    sorted(tree(wt).caches(&[]).unwrap())
}

fn folders(wt: &Path) -> Vec<String> {
    sorted(tree(wt).build_folders(&[]).unwrap())
}

fn kind(wt: &Path, path: &str) -> Kind {
    let all = tree(wt).left_out().unwrap();
    all.into_iter().find(|l| l.path == path).unwrap().kind
}

const NOTHING: [&str; 0] = [];

#[test]
fn cargos_incremental_folders_and_python_caches_are_caches_wherever_they_are() {
    let (_temp, wt) = with(
        "caches",
        "target/\nout/\n__pycache__/\n.pytest_cache/\n.mypy_cache/\n.ruff_cache/\n.venv/\n",
        &[
            ("Cargo.toml", ""),
            ("py/__pycache__/a.cpython-312.pyc", "x"),
            (".pytest_cache/v/cache/lastfailed", "{}"),
            (".pytest_cache/CACHEDIR.TAG", TAG),
            (".mypy_cache/3.12/a.json", "x"),
            (".ruff_cache/0.9.1/a", "x"),
            // Part of what was installed.
            (".venv/pyvenv.cfg", ""),
            (".venv/lib/__pycache__/a.pyc", "x"),
        ],
    );
    for at in ["target/debug", "target/mt/debug", "out/arm/release"] {
        cargo_built(&wt, at);
    }
    assert_eq!(
        caches(&wt),
        [
            ".mypy_cache",
            ".pytest_cache",
            ".ruff_cache",
            "out/arm/release/incremental",
            "py/__pycache__",
            "target/debug/incremental",
            "target/mt/debug/incremental",
        ]
    );
    assert_eq!(
        folders(&wt),
        ["out/arm/release", "target/debug", "target/mt/debug"]
    );
    assert_eq!(kind(&wt, "target"), Kind::Built);
}

#[test]
fn a_folder_with_a_caches_name_and_something_else_in_it_is_none() {
    let (_temp, wt) = with(
        "not-caches",
        "target/\nincremental/\n__pycache__/\n.pytest_cache/\n",
        &[
            ("incremental/app-1/s-a/x", "no cargo build around it"),
            ("a/__pycache__/a.pyc", "x"),
            ("a/__pycache__/notes.md", "mine"),
            // A plugin's own folder, where some keep what they downloaded.
            (".pytest_cache/d/models/big.bin", "x"),
            (".pytest_cache/v/cache/lastfailed", "{}"),
        ],
    );
    cargo_built(&wt, "target/debug");
    put(&wt, &[("target/debug/incremental/notes.md", "mine")]);
    assert_eq!(caches(&wt), NOTHING);
    assert_eq!(kind(&wt, "a/__pycache__"), Kind::Mixed);
}

#[test]
fn whole_build_folders_of_the_tools_that_are_known() {
    let (_temp, wt) = with(
        "tools",
        "target/\nbuild/\n.next/\n",
        &[
            ("java/pom.xml", ""),
            ("java/target/classes/A.class", "x"),
            ("java/target/app.jar", "x"),
            ("android/build.gradle.kts", ""),
            ("android/build/outputs/a.apk", "x"),
            ("web/package.json", ""),
            ("web/.next/BUILD_ID", "x"),
            ("web/.next/server/a.js", "x"),
            // With what it fetched while it built.
            ("news/package.json", ""),
            ("news/.next/BUILD_ID", "x"),
            ("news/.next/cache/fetch-cache/1", "x"),
        ],
    );
    assert_eq!(folders(&wt), ["android/build", "java/target", "web/.next"]);
    assert_eq!(kind(&wt, "news/.next"), Kind::Downloads);
}

#[test]
fn a_tag_alone_makes_nothing_a_build_folder() {
    let (_temp, wt) = with(
        "tag",
        "cache/\ntarget/\n",
        &[
            ("cache/CACHEDIR.TAG", TAG),
            ("cache/a", "x"),
            ("Cargo.toml", ""),
            ("target/CACHEDIR.TAG", TAG),
            ("target/a", "x"),
        ],
    );
    assert_eq!((caches(&wt).len(), folders(&wt).len()), (0, 0));
    assert_eq!(kind(&wt, "cache"), Kind::Other);
    assert_eq!(kind(&wt, "target"), Kind::Mixed);
}

#[test]
fn a_hugging_face_model_cache_stays() {
    let (_temp, wt) = with(
        "models",
        ".hf/\ntarget/\n",
        &[
            (".hf/hub/CACHEDIR.TAG", TAG),
            (".hf/hub/models--org--name/blobs/1", "x"),
            ("Cargo.toml", ""),
            ("target/hub/CACHEDIR.TAG", TAG),
            ("target/hub/models--org--name/blobs/1", "x"),
        ],
    );
    cargo_built(&wt, "target/debug");
    // One inside a build folder is not touched by what goes from beside it.
    assert_eq!(folders(&wt), ["target/debug"]);
    assert_eq!(kind(&wt, ".hf"), Kind::Downloads);
    assert_eq!(kind(&wt, "target"), Kind::Downloads);
}

#[test]
fn cargos_downloads_stay() {
    let (_temp, wt) = with(
        "cargo-home",
        ".cargo-home/\n",
        &[
            ("Cargo.toml", ""),
            (".cargo-home/registry/CACHEDIR.TAG", TAG),
            (".cargo-home/registry/cache/a.crate", "x"),
            (".cargo-home/git/CACHEDIR.TAG", TAG),
            (".cargo-home/git/db/lib-1/HEAD", "x"),
            (".cargo-home/git/checkouts/lib-1/a/src/lib.rs", "x"),
        ],
    );
    assert_eq!((caches(&wt).len(), folders(&wt).len()), (0, 0));
    assert_eq!(kind(&wt, ".cargo-home"), Kind::Downloads);
}

#[test]
fn gradles_downloads_in_the_project_stay() {
    let (_temp, wt) = with(
        "gradle",
        ".gradle/\nbuild/\n",
        &[
            ("build.gradle", ""),
            (".gradle/caches/modules-2/files-2.1/a.jar", "x"),
            (".gradle/wrapper/dists/gradle-9/a", "x"),
            ("build/classes/A.class", "x"),
        ],
    );
    assert_eq!(folders(&wt), ["build"]);
    assert_eq!(kind(&wt, ".gradle"), Kind::Downloads);
}

#[test]
fn a_cmake_build_and_the_sources_it_fetched_stay() {
    let (_temp, wt) = with(
        "cmake",
        "build/\nplain/\n",
        &[
            ("CMakeLists.txt", ""),
            ("build/CMakeCache.txt", ""),
            ("build/CMakeFiles/a.o", "x"),
            ("build/_deps/lib-src/a.c", "x"),
            ("plain/CMakeCache.txt", ""),
            ("plain/CMakeFiles/a.o", "x"),
        ],
    );
    assert_eq!(folders(&wt), NOTHING);
    assert_eq!(kind(&wt, "build"), Kind::Downloads);
    assert_eq!(kind(&wt, "plain"), Kind::Mixed);
}

#[test]
fn swifts_checkouts_stay() {
    let (_temp, wt) = with(
        "swift",
        ".build/\n",
        &[
            ("Package.swift", ""),
            (".build/checkouts/lib/a.swift", "x"),
            (".build/debug/a.o", "x"),
        ],
    );
    assert_eq!(folders(&wt), NOTHING);
    assert_eq!(kind(&wt, ".build"), Kind::Downloads);
}

#[test]
fn a_dotnet_apps_own_database_stays() {
    let (_temp, wt) = with(
        "dotnet",
        "bin/\nobj/\n",
        &[
            ("app.csproj", ""),
            ("bin/Debug/net9.0/app.dll", "x"),
            ("bin/Debug/net9.0/app.db", "the app's own"),
            ("obj/project.assets.json", "{}"),
        ],
    );
    assert_eq!(folders(&wt), NOTHING);
    assert_eq!(kind(&wt, "bin"), Kind::Mixed);
}

#[test]
fn results_and_notes_saved_in_a_build_folder_stay() {
    let (_temp, wt) = with(
        "notes",
        "target/\n",
        &[
            ("Cargo.toml", ""),
            ("target/CACHEDIR.TAG", TAG),
            ("target/notes.md", "mine"),
            ("target/results/run-1.csv", "1,2"),
            ("java/pom.xml", ""),
            ("java/target/classes/A.class", "x"),
            ("java/target/notes.md", "mine"),
        ],
    );
    cargo_built(&wt, "target/debug");
    cargo_built(&wt, "target/release");
    // Beside the programs, which each have their `.d` file.
    put(&wt, &[("target/release/results.json", "mine")]);
    assert_eq!(folders(&wt), ["target/debug"]);
    assert_eq!(kind(&wt, "target"), Kind::Mixed);
    assert_eq!(kind(&wt, "java/target"), Kind::Mixed);
}

#[test]
fn a_build_folder_with_a_download_in_it_stays() {
    let (_temp, wt) = with("fetched", "target/\n", &[("Cargo.toml", "")]);
    cargo_built(&wt, "target/debug");
    put(
        &wt,
        &[("target/debug/build/engine-1/out/engine.tar.gz", "x")],
    );
    assert_eq!(caches(&wt), ["target/debug/incremental"]);
    assert_eq!(folders(&wt), NOTHING);
    assert_eq!(kind(&wt, "target"), Kind::Downloads);
}

#[test]
fn what_somebody_made_or_installed_is_never_named() {
    let (_temp, wt) = with(
        "never",
        ".env\ndata/\ndist/\nbuild/\nnode_modules/\n.venv/\n.uv/\nclone/\n",
        &[
            (".env", "KEY=1"),
            ("data/measured.csv", "1,2"),
            ("package.json", ""),
            ("dist/report.pdf", "x"),
            ("build/plan.md", "x"),
            ("node_modules/p/i.js", "x"),
            (".venv/pyvenv.cfg", ""),
            (".uv/wheels-v5/a", "x"),
            // Another repository's own.
            ("clone/Cargo.toml", ""),
            ("clone/.git/HEAD", "x"),
        ],
    );
    cargo_built(&wt, "clone/target/debug");
    cargo_built(&wt, "node_modules/p/target/debug");
    assert_eq!((caches(&wt).len(), folders(&wt).len()), (0, 0));
    for path in ["node_modules", ".venv", ".uv"] {
        assert_eq!(kind(&wt, path), Kind::Downloads);
    }
    for path in [".env", "data", "dist", "build", "clone"] {
        assert_eq!(kind(&wt, path), Kind::Other);
    }
}

#[test]
fn a_build_folder_that_holds_a_tracked_file_or_is_kept_stays() {
    let (_temp, wt) = with("tracked", "target/\n", &[("Cargo.toml", "")]);
    for at in ["target/debug", "target/release", "target/mt/debug"] {
        cargo_built(&wt, at);
    }
    git(&wt, &["add", "-f", "target/release/app.d"]).unwrap();
    let kept = ["target/mt".to_string()];
    assert_eq!(tree(&wt).build_folders(&kept).unwrap(), ["target/debug"]);
    assert_eq!(
        tree(&wt).build_folders(&["target".to_string()]).unwrap(),
        NOTHING
    );
}

#[test]
fn what_a_task_made_is_named_by_its_highest_folder_and_nothing_older_is() {
    let (_temp, wt) = with("made", "data/\n", &[]);
    let base = head(&wt).unwrap();
    put(
        &wt,
        &[
            ("film/raw/one.mov", "x"),
            ("film/two.mov", "x"),
            ("mixed/new.txt", "x"),
            ("mixed/data/results.csv", "left out"),
            ("a.txt", "changed, and older than the task"),
        ],
    );
    let made = || sorted(tree(&wt).made_since(&base).unwrap());
    assert_eq!(made(), ["film", "mixed/new.txt"]);
    commit_all(&wt, "the task's", "test").unwrap().unwrap();
    assert_eq!(made(), ["film", "mixed/new.txt"]);
    std::fs::remove_dir_all(wt.join("film")).unwrap();
    assert_eq!(made(), ["mixed/new.txt"]);
}

#[test]
fn a_link_is_no_build_folder() {
    let (temp, wt) = with("link", "target\n", &[("Cargo.toml", "")]);
    cargo_built(&temp, "elsewhere/debug");
    std::os::unix::fs::symlink(temp.join("elsewhere"), wt.join("target")).unwrap();
    assert_eq!((caches(&wt).len(), folders(&wt).len()), (0, 0));
}

#[test]
fn a_copy_is_judged_by_the_worktrees_repository() {
    let (temp, wt) = with("copy", "target/\n", &[]);
    let copy = temp.join("copy");
    put(
        &copy,
        &[
            (".gitignore", "target/\n"),
            // What the copy says its repository is does not count.
            (".git", "gitdir: /nowhere/at/all\n"),
            ("a.txt", "one\n"),
            ("Cargo.toml", ""),
            ("new.txt", "the agent's"),
        ],
    );
    cargo_built(&copy, "target/debug");
    let tree = Tree {
        worktree: &wt,
        copy: Some(&copy),
    };
    assert_eq!(tree.build_folders(&[]).unwrap(), ["target/debug"]);
    assert!(!tree.wholly_left_out("new.txt"));
    assert!(!tree.wholly_left_out("a.txt"));
}
